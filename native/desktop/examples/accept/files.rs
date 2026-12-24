use searchdbpad_desktop::Failure;
use searchdbpad_desktop::transfer::{self, Control, Destination, Export, Format, Phase};
use std::io::{BufWriter, Write};

impl Fixture {
    async fn files(&mut self) -> Test<()> {
        let solr = self.solr();
        let dest = Destination {
            session: self.s.clone(),
            id: ID.into(),
            target: self.target.clone(),
            solr,
        };
        let commit = if solr { Commit::Hard } else { Commit::Server };
        let input = self.root.join("large.json");
        let path = self.root.join("roundtrip.json");
        let cancel_path = self.root.join("stopped.csv");
        let source = fs::File::create_new(&input).map_err(|_| "create synthetic file")?;
        let count = 10000;
        let padding = "fixture0123456789".repeat(620);
        let mut stream = BufWriter::new(source);
        writeln!(stream, "[").unwrap();
        for n in 0..count {
            let mut fields = json!({"sequence_i":n,"city_s":"北京","body_s":padding});
            if solr {
                fields[self.key()] = format!("fixture-{n}").into();
            } else {
                fields = json!({"_id":format!("fixture-{n}"),"_source":fields});
            }
            if n > 0 {
                writeln!(stream, ",").unwrap();
            }
            write!(stream, "{fields}").unwrap();
        }
        writeln!(stream, "]").unwrap();
        stream.flush().unwrap();
        drop(stream);
        let scan = || {
            transfer::preview(&input, Format::Json, solr, &Control::default())
                .map_err(|_| "preview")
        };
        let reviewed = scan()?;
        check(
            reviewed.count() == count && reviewed.bytes() >= 100 * 1024 * 1024,
            "100 MiB guard",
        )?;
        self.measures["inputBytes"] = reviewed.bytes().into();
        self.pass("stream preview 100 MiB and 10,000 records");
        let signal = Arc::new(Control::default());
        let watcher = cancel_after_batch(signal.clone(), Phase::Writing);
        let r = dest
            .import(reviewed, ImportMode::Append, commit, &self.target, &signal)
            .await;
        watcher.join().unwrap();
        let progress = signal.progress();
        check(
            matches!(r, Err(Failure::Cancelled))
                && progress.success > 0
                && progress.success < count,
            "cancelled import",
        )?;
        self.measures["completedBeforeImportCancel"] = progress.success.into();
        self.pass("cancelled import after a committed batch; no rollback assumed");
        let started = Instant::now();
        let full = dest
            .import(
                scan()?,
                ImportMode::Replace,
                commit,
                &self.target,
                &Control::default(),
            )
            .await
            .map_err(|e| {
                eprintln!("Import failed: {e:?}");
                "replace import"
            })?;
        check(
            full.cleared && full.success == count && full.failed == 0,
            "import totals",
        )?;
        self.measures["importMs"] = json!(started.elapsed().as_millis());
        self.measures["written"] = full.success.into();
        let first = self.find(0, 1).await?;
        check(first["total"] == count, "query confirms imported total")?;
        self.pass("replace after cancellation and read back 10,000 matches");
        let request = |path: PathBuf, format| Export {
            path,
            format,
            limit: count,
            query: if solr {
                json!({"q":"*:*","sort":"sequence_i asc"})
            } else {
                json!({"query":{"match_all":{}},"sort":[{"sequence_i":"asc"}]})
            },
        };
        let signal = Arc::new(Control::default());
        let watcher = cancel_after_batch(signal.clone(), Phase::Fetching);
        let r = dest
            .export(request(cancel_path.clone(), Format::Csv), &signal)
            .await;
        watcher.join().unwrap();
        check(
            matches!(r, Err(Failure::Cancelled))
                && !cancel_path.exists()
                && signal.progress().processed > 0,
            "cancelled export",
        )?;
        self.measures["fetchedBeforeExportCancel"] = signal.progress().processed.into();
        self.pass("cancelled CSV and discarded unfinished destination");
        let start = Instant::now();
        let exported = dest
            .export(request(path.clone(), Format::Json), &Control::default())
            .await
            .map_err(|e| {
                eprintln!("Export failed: {e:?}");
                "complete export"
            })?;
        self.measures["exportMs"] = json!(start.elapsed().as_millis());
        self.measures["exported"] = exported.processed.into();
        self.measures["outputBytes"] = exported.bytes.into();
        let result = transfer::preview(&path, Format::Json, solr, &Control::default())
            .map_err(|_| "re-read export")?;
        check(
            result.count() == count
                && result.sample()[0]["fields"]["sequence_i"] == 0
                && result.sample()[9]["fields"]["sequence_i"] == 9
                && exported.success == count
                && exported.bytes >= 100 * 1024 * 1024,
            "export count and order",
        )?;
        drop(result);
        self.pass("stream export and parse 100 MiB and 10,000 records");
        for format in [Format::Csv, Format::Ndjson] {
            let target = self.root.join(format!("sample.{}", format.extension()));
            let mut small = request(target.clone(), format);
            small.limit = 231;
            let result = dest.export(small, &Control::default()).await;
            if solr && format == Format::Ndjson {
                check(
                    matches!(result, Err(Failure::Unsupported)) && !target.exists(),
                    "Solr format gate",
                )?;
            } else {
                check(
                    result.map_err(|_| "sample export")?.success == 231,
                    "sample rows",
                )?;
                let reviewed = transfer::preview(&target, format, solr, &Control::default())
                    .map_err(|_| "sample read")?;
                check(reviewed.count() == 231, "sample round trip")?;
                let r = dest
                    .import(
                        reviewed,
                        ImportMode::Append,
                        commit,
                        &self.target,
                        &Control::default(),
                    )
                    .await
                    .map_err(|_| "sample re-import")?;
                check(r.success == 231 && r.failed == 0, "sample appended")?;
            }
        }
        check(
            fs::read_dir(&self.root)
                .unwrap()
                .flatten()
                .all(|e| e.path().extension().is_none_or(|x| x != "partial")),
            "temporary files left over",
        )?;
        self.measures["residualParts"] = 0.into();
        self.pass("CSV and engine-specific formats, no partial files");
        Ok(())
    }
}
fn cancel_after_batch(signal: Arc<Control>, phase: Phase) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let start = Instant::now();
        while start.elapsed().as_secs() < 15 {
            let p = signal.progress();
            if p.phase == phase && p.processed > 0 {
                signal.cancel();
                break;
            }
            if p.phase == Phase::Done || signal.cancelled() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    })
}
