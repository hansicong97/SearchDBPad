use super::*;
use searchdbpad_desktop::authority::Authority;

impl Workbench {
    pub(crate) fn choose_authority(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_connect(w, cx) || self.panel.is_some() {
            return;
        }
        let address = self.active().endpoint(cx);
        if self.active_mut().authority.take().is_some() {
            self.active_mut().clear_password(w, cx);
            self.active_mut().test_message = "已移除临时证书".into();
            cx.notify();
            return;
        }
        if !address.url.to_ascii_lowercase().starts_with("https://")
            || !searchdbpad_transport::valid_endpoint(ENGINES[address.engine], &address.url)
        {
            self.active_mut().error = "请先填写有效的 HTTPS 地址".into();
            cx.notify();
            return;
        }
        self.open_panel(Library, w, cx);
        let Some(panel) = self.panel.as_mut() else {
            return;
        };
        let id = panel.id;
        panel.pending_file = true;
        let endpoint = address.url;
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择单张 PEM 公共证书".into()),
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = match picker.await {
                Ok(Ok(Some(files))) if files.len()==1 => {
                    let path=files.into_iter().next().unwrap();
                    cx.background_executor()
                        .spawn(async move { Authority::load(&endpoint,&path).map(Some) })
                        .await
                }
                Ok(Ok(None))=>Ok(None),
                _=>Err(Failure::Io),
            };
            let _=this.update_in(cx,|s,w,cx|{
                let Some(panel)=s.panel.as_mut().filter(|p|p.id==id) else {return};
                panel.pending_file=false;
                match result {
                    Ok(Some(authority)) => {
                        let endpoint=authority.root.endpoint();
                        let host=endpoint.split_once("://").and_then(|(_,v)|v.split('/').next()).unwrap_or_default().to_owned();
                        let fingerprint=authority.fingerprint.split(':').collect::<Vec<_>>()
                            .chunks(16).map(|part|part.join(":")).collect::<Vec<_>>().join("\n");
                        let detail=format!("{endpoint}\n证书 SHA-256\n{fingerprint}\n请与服务管理员核对。仅下次连接或测试额外信任此证书，仍会验证主机名。不会写入系统或自动使用已保存的密码。");
                        panel.prompt(Confirm::Authority(Box::new(authority)), "确认临时信任证书", detail, &host, w, cx);
                    }
                    Ok(None) => s.close_panel(w,cx),
                    Err(_) => {
                        s.close_panel(w,cx);
                        s.active_mut().error="请选择单张 PEM 公共证书（最多 64 KiB），不接受私钥或证书包".into();
                        cx.notify();
                    }
                }
            });
        }).detach();
        cx.notify();
    }

    pub(super) fn attach_authority(
        &mut self,
        authority: Authority,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_panel(w, cx);
        if !self.can_connect(w, cx) || authority.root.endpoint() != self.active().endpoint(cx).url {
            self.active_mut().error = "地址已改变，请重新选择证书".into();
            cx.notify();
            return;
        }
        let ws = self.active_mut();
        ws.clear_password(w, cx);
        ws.error.clear();
        ws.test_message = if ws.basic {
            "下次请求将使用临时证书，请手动填写密码"
        } else {
            "下次请求将使用临时证书"
        }
        .into();
        ws.authority = Some(authority);
        cx.notify();
    }
}
