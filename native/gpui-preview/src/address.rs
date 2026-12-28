//! The form splits a service URL for editing. Validation of the assembled
//! endpoint, HTTP consent and credential ownership stay at the existing gates.
use super::*;
use std::net::Ipv6Addr;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormMode {
    #[default]
    New,
    Settings,
    Password,
    Opening,
    Retry,
}

#[derive(PartialEq, Eq)]
struct Parts {
    https: bool,
    host: String,
    port: String,
    path: String,
}

type Check<T> = Result<T, &'static str>;
const INVALID: &str = "请核对服务地址。地址中不能包含账号、密码、参数或片段。";

impl Parts {
    fn parse(raw: &str, https: bool) -> Check<Self> {
        let raw = raw.trim();
        let (https, rest) = match raw.split_once("://") {
            Some((s, rest)) if s.eq_ignore_ascii_case("https") => (true, rest),
            Some((s, rest)) if s.eq_ignore_ascii_case("http") => (false, rest),
            Some(_) => return Err("请选择 HTTP 或 HTTPS。"),
            None => (https, raw),
        };
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let (host, port) = if let Some(ip) = authority.strip_prefix('[') {
            let (_, suffix) = ip.split_once(']').ok_or(INVALID)?;
            (
                &authority[..authority.len() - suffix.len()],
                suffix.strip_prefix(':'),
            )
        } else if authority.parse::<Ipv6Addr>().is_ok() {
            (authority, None)
        } else {
            authority
                .split_once(':')
                .map_or((authority, None), |(h, p)| (h, Some(p)))
        };
        if port == Some("")
            || (authority.starts_with('[') && port.is_none() && host != authority)
            || authority.contains(['@', '?', '#'])
        {
            return Err(INVALID);
        }
        let parts = Self {
            https,
            host: host.to_owned(),
            port: port.unwrap_or_default().to_owned(),
            path: path.trim_end_matches('/').to_owned(),
        };
        parts.url()?;
        Ok(parts)
    }

    fn url(&self) -> Check<String> {
        let host = self.host.trim();
        let port = self.port.trim();
        let path = self.path.trim().trim_end_matches('/');
        if host.is_empty() {
            return Err("请填写 IP 地址或域名。");
        }
        if host.contains(['/', '@', '?', '#']) {
            return Err(INVALID);
        }
        let mut url = String::from(if self.https { "https://" } else { "http://" });
        if host.parse::<Ipv6Addr>().is_ok() {
            url.push_str(&format!("[{host}]"));
        } else {
            if host.contains(':') && !(host.starts_with('[') && host.ends_with(']')) {
                return Err(INVALID);
            }
            url.push_str(host);
        }
        if !port.is_empty() {
            if !port.bytes().all(|b| b.is_ascii_digit()) || port.parse::<u16>().unwrap_or(0) == 0 {
                return Err("端口号范围为 1–65535。");
            }
            url.push(':');
            url.push_str(port);
        }
        if !path.is_empty() {
            if !path.starts_with('/') {
                url.push('/');
            }
            url.push_str(path);
        }
        if url.len() > 2048 || !searchdbpad_transport::valid_endpoint(ENGINES[0], &url) {
            return Err(INVALID);
        }
        Ok(url)
    }
}

fn combined(host: &str) -> bool {
    host.contains('/')
        || host.matches(':').count() == 1
        || host.starts_with('[') && host.contains("]:")
}

impl Workspace {
    // A manually typed URL is split on leaving the field, never in the
    // middle of an incomplete host, port or IME composition.
    pub(crate) fn split_typed_address(&mut self, w: &mut Window, cx: &mut App) {
        let text = self.url.read(cx).value();
        if self.form
            && self.handshake.is_none()
            && combined(&text)
            && let Ok(parts) = Parts::parse(&text, self.https)
        {
            self.populate_address(parts, w, cx);
        }
    }

    pub(crate) fn service_url(&self, cx: &App) -> Check<String> {
        let host = self.url.read(cx).value();
        // Allow a complete address typed into the host field as well as a paste.
        if combined(&host) {
            return Parts::parse(&host, self.https)?.url();
        }
        Parts {
            https: self.https,
            host: host.to_string(),
            port: self.port.read(cx).value().to_string(),
            path: self.path.read(cx).value().to_string(),
        }
        .url()
    }

    pub(crate) fn set_address(&mut self, raw: &str, w: &mut Window, cx: &mut App) {
        self.authority = None;
        self.clear_password(w, cx);
        match Parts::parse(raw, self.https) {
            Ok(parts) => self.populate_address(parts, w, cx),
            Err(message) => {
                // A rejected paste must never silently leave a previous
                // endpoint available behind the validation error.
                self.url.update(cx, |e, cx| e.set_value("", w, cx));
                self.error = message.into();
            }
        }
    }

    fn populate_address(&mut self, mut parts: Parts, w: &mut Window, cx: &mut App) {
        if self.engine == 2 && parts.path.is_empty() && self.profile.is_none() {
            parts.path = "/solr".into();
        }
        self.https = parts.https;
        self.path_visible = !parts.path.is_empty();
        for (input, value) in [
            (&self.url, parts.host),
            (&self.port, parts.port),
            (&self.path, parts.path),
        ] {
            input.update(cx, |e, cx| e.set_value(value, w, cx));
        }
        self.error.clear();
    }

    pub(crate) fn load_address(&mut self, address: &Address, w: &mut Window, cx: &mut App) {
        self.engine = address.engine;
        self.basic = !address.username.is_empty();
        self.form_folder = address.folder.clone();
        self.alias
            .update(cx, |e, cx| e.set_value(address.name.clone(), w, cx));
        self.user
            .update(cx, |e, cx| e.set_value(address.username.clone(), w, cx));
        self.set_address(&address.url, w, cx);
    }

    pub(crate) fn pasted_address(
        &mut self,
        text: &str,
        host_field: bool,
        w: &mut Window,
        cx: &mut App,
    ) -> bool {
        if self.handshake.is_some()
            || !self.form
            || !(text.contains([':', '@', '?', '#']) || host_field && text.contains('/'))
        {
            return false;
        }
        self.set_address(text, w, cx);
        self.url.update(cx, |e, cx| e.focus(w, cx));
        true
    }
}

impl Workbench {
    pub(crate) fn check_address(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let ws = self.active_mut();
        ws.split_typed_address(w, cx);
        let result = ws.service_url(cx).and_then(|url| {
            if ws.engine == 2 && !url.ends_with("/solr") {
                Err("请在服务路径中填写 /solr，例如 /search/solr。")
            } else if ws.basic && ws.user.read(cx).value().trim().is_empty() {
                Err("请填写用户名。")
            } else if ws.basic && ws.endpoint(cx).needs_http_consent() {
                Err("远程账号密码连接请使用 HTTPS。未发送任何凭据。")
            } else {
                Ok(())
            }
        });
        if let Err(message) = result {
            ws.clear_password(w, cx);
            ws.error = message.into();
            let field = if message.starts_with("端口") {
                &ws.port
            } else if message.contains("/solr") {
                ws.path_visible = true;
                &ws.path
            } else if message.contains("用户名") {
                &ws.user
            } else {
                &ws.url
            };
            field.update(cx, |e, cx| e.focus(w, cx));
            cx.notify();
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::Parts;

    #[test]
    fn complete_address_round_trips_without_inventing_a_port() {
        for raw in [
            "http://127.0.0.1:9200",
            "https://es.test",
            "https://[::1]:8443/proxy/solr",
            "http://[fe80::a]",
        ] {
            let parts = Parts::parse(raw, false).unwrap();
            assert_eq!(parts.url().unwrap(), raw);
        }
        assert_eq!(
            Parts::parse("es.test:9301/path/", true)
                .unwrap()
                .url()
                .unwrap(),
            "https://es.test:9301/path"
        );
        assert_eq!(
            Parts::parse("::1", false).unwrap().url().unwrap(),
            "http://[::1]"
        );
    }
    #[test]
    fn reject_ambiguous_or_sensitive_paste_without_echoing_input() {
        for raw in [
            "",
            "ftp://es.test",
            "https://a:pass@es.test",
            "es.test/a/../b",
            "host:0",
            "host:",
            "host:65536",
            "es.test/?token=abc",
            "es.test/#fragment",
            "[::1]evil",
            "http://[::1]:",
            "http://1.2.3.999",
            "es.test:123/a%2fb",
        ] {
            assert!(Parts::parse(raw, false).is_err());
        }
    }
}
