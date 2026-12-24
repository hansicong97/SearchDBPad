use searchdbpad_desktop::{
    Failure,
    transfer::{Control, Format, Phase, preview},
};
use std::fs;
use std::path::PathBuf;
struct Source {
    path: PathBuf,
}
impl Source {
    fn new(v: &str) -> Self {
        let path = std::env::temp_dir().join(format!("fixture-{}.txt", uuid::Uuid::new_v4()));
        fs::write(&path, v).unwrap();
        Self { path }
    }
    fn scan(
        &self,
        format: Format,
        solr: bool,
    ) -> searchdbpad_desktop::Result<searchdbpad_desktop::transfer::Reviewed> {
        preview(&self.path, format, solr, &Control::default())
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[test]
fn typed_json_and_native_document_differ() {
    let src = Source::new(
        "\u{feff} [ {\"_id\":\"a\",\"_source\":{\"city\":\"北}京\",\"tags\":[{},{}]}}, {\"id\":\"b\",\"fields\":{\"key\":2}} ] \n",
    );
    let status = Control::default();
    let es = preview(&src.path, Format::Json, false, &status).unwrap();
    assert_eq!(es.count(), 2);
    assert_eq!(es.sample()[0]["fields"]["city"], "北}京");
    assert_eq!(es.sample()[1]["id"], "b");
    assert_eq!(status.progress().phase, Phase::Ready);
    let solr = src.scan(Format::Json, true).unwrap();
    assert_eq!(solr.sample()[0]["fields"]["_id"], "a");
    #[cfg(windows)]
    assert!(fs::write(&src.path, "[]").is_err());
}
#[test]
fn malformed_arrays_and_duplicate_keys_are_blocked() {
    for text in [
        "[]",
        "{}",
        "[1]",
        "[{},]",
        "[{\"v\":1,\"v\":2}]",
        "[{}{}]",
        "[{}, {]",
        "[{}] after",
        "[{\"x\":9007199254740993}]",
    ] {
        assert!(Source::new(text).scan(Format::Json, false).is_err());
    }
}
#[test]
fn action_pairs_cannot_override_target_or_carry_mutations() {
    let text = "{\"index\":{\"_index\":\"other\",\"_id\":\"a\"}}\r\n{\"aa\":1}\r\n{\"create\":{}}\n{\"aa\":2}\n";
    let src = Source::new(text);
    let result = src.scan(Format::Ndjson, false).unwrap();
    assert_eq!(result.count(), 2);
    assert_eq!(result.sample()[0]["id"], "a");
    assert!(result.sample()[0].get("_index").is_none());
    assert!(matches!(
        src.scan(Format::Ndjson, true),
        Err(Failure::Unsupported)
    ));
    for text in [
        "{\"delete\":{}}\n{}",
        "{\"update\":{}}",
        "{\"index\":{}}",
        "{\"index\":{}}\n{}\n{}",
    ] {
        assert!(Source::new(text).scan(Format::Ndjson, false).is_err());
    }
}
#[test]
fn strict_csv_bom_quotes_and_multiline() {
    let src = Source::new("\u{feff}_id,name,notes\r\nx,\"张,三\",\"a\r\nb\"\"c\"\r\n");
    let result = src.scan(Format::Csv, false).unwrap();
    assert_eq!(result.sample()[0]["id"], "x");
    assert_eq!(result.sample()[0]["fields"]["notes"], "a\r\nb\"c");
    assert_eq!(
        src.scan(Format::Csv, true).unwrap().sample()[0]["fields"]["_id"],
        "x"
    );
    for text in [
        "x,x\n1,2",
        "x,y\n1",
        "x\nnon\"quote",
        "x\n\"unclosed",
        "x\n\"x\"d",
        "x,\n1,2",
    ] {
        assert!(Source::new(text).scan(Format::Csv, false).is_err());
    }
}
#[test]
fn cancel_and_limits() {
    let ctl = Control::default();
    ctl.cancel();
    let s = Source::new("[{}]");
    assert!(matches!(
        preview(&s.path, Format::Json, false, &ctl),
        Err(Failure::Cancelled)
    ));
    let s = Source::new(&format!(
        "[{{\"long\":\"{}\"}}]",
        "a".repeat(2 * 1024 * 1024)
    ));
    assert!(matches!(
        s.scan(Format::Json, false),
        Err(Failure::Capacity)
    ));
}

#[test]
fn rejects_expanded_csv_after_the_preview_sample() {
    let input = Source::new(&format!(
        "field\n{}{}\n",
        "ok\n".repeat(401),
        "\\".repeat(1024 * 1024 + 1)
    ));
    let control = Control::default();
    assert!(matches!(
        preview(&input.path, Format::Csv, false, &control),
        Err(Failure::Capacity)
    ));
    assert_eq!(control.progress().failed_rows, vec![402]);
}
#[cfg(windows)]
#[test]
fn reviewed_input_cannot_be_replaced_by_another_writer() {
    let input = Source::new("[{}]");
    let review = input.scan(Format::Json, false).unwrap();
    assert!(std::fs::write(&input.path, "[]").is_err());
    assert!(std::fs::remove_file(&input.path).is_err());
    drop(review);
    std::fs::write(&input.path, "[]").unwrap();
}
