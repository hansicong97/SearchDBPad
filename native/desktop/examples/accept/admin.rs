impl Fixture {
    async fn verify_remote_cancel(&mut self, dest: &str) -> Test<()> {
        // One doc per batch and a bounded rate keep the test independent of
        // disk speed. Cancel only the exact id returned on this random cluster.
        let task = self
            .apply(self.cmd(Action::Reindex).with(json!({
                "source":{"index":self.target, "size":1},"dest":{"index":dest},
                "requests_per_second":1
            })))
            .await?;
        let id = task["task"].as_str().ok_or("reindex task id")?;
        let mut running = false;
        for _ in 0..100 {
            let status = self.read(Inspect::Task, id).await?;
            if status["completed"] == false
                && status["task"]["cancellable"] == true
                && status["task"]["status"]["batches"]
                    .as_u64()
                    .is_some_and(|n| n > 0)
            {
                running = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        check(running, "throttled task never observed running")?;
        let start = Instant::now();
        let response = self.apply(self.cmd(Action::CancelTask).named(id)).await?;
        check(response["cancelRequested"] == true, "cancel task request")?;
        for _ in 0..180 {
            let status = self.read(Inspect::Task, id).await?;
            if status["completed"] == true {
                self.measures["taskCancellation"] = json!({
                    "msUntilObserved":start.elapsed().as_millis(),
                    "completed":status["completed"],
                    "cancelled":status["cancelled"],
                    "batches":status["counts"]["batches"],
                    "total":status["counts"]["total"],
                });
                check(status["cancelled"] == true, "task not cancelled")?;
                self.pass("throttled reindex observed running, cancel accepted and task completed as cancelled");
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(75)).await;
        }
        Err("task cancellation timed out")
    }

    async fn admin(&mut self) -> Test<()> {
        use Action::*;
        for kind in [
            Inspect::Health,
            Inspect::Resources,
            Inspect::Settings,
            Inspect::Mapping,
            Inspect::Shards,
            Inspect::Nodes,
            Inspect::Tasks,
        ] {
            self.read(kind, "").await?;
        }
        self.pass("health, nodes, indices, shards, settings, mappings and tasks");
        self.apply(
            self.cmd(Settings)
                .with(json!({"index":{"refresh_interval":"2s"}})),
        )
        .await?;
        self.apply(
            self.cmd(Mapping)
                .with(json!({"properties":{"stage":{"type":"keyword"}}})),
        )
        .await?;
        let schema = self.read(Inspect::Schema, "").await?;
        check(
            schema["fields"]
                .as_array()
                .is_some_and(|rows| rows.iter().any(|r| r["name"] == "stage")),
            "mapping read back",
        )?;
        self.pass("settings and mapping update");
        for kind in [Refresh, Flush, ClearCache, Merge] {
            let mut c = self.cmd(kind);
            if kind == Merge {
                c.body = json!({"max_num_segments":1});
            }
            self.apply(c).await?;
        }
        self.pass("refresh, flush, clear cache and force merge");
        let alias = format!("{}-alias", self.target);
        self.apply(self.cmd(AddAlias).named(&alias)).await?;
        check(
            self.read(Inspect::Aliases, "")
                .await?
                .as_array()
                .is_some_and(|rows| rows.iter().any(|r| r["alias"] == alias)),
            "alias read back",
        )?;
        self.apply(self.cmd(RemoveAlias).named(&alias)).await?;
        self.pass("add/list/remove alias");
        let mut templates = vec![(
            PutLegacyTemplate,
            Inspect::LegacyTemplate,
            DeleteLegacyTemplate,
        )];
        if self.modern() {
            templates.push((PutTemplate, Inspect::Template, DeleteTemplate));
        }
        for (put, get, delete) in templates {
            let name = format!("{}-template", self.target);
            self.apply(self.cmd(put).named(&name).with(json!({"index_patterns":[format!("{}-temp-*",self.target)],"settings":{"number_of_replicas":0}}))).await?;
            check(
                self.read(get, &name).await?.is_object(),
                "template read back",
            )?;
            self.read(Inspect::Templates, "").await?;
            self.apply(self.cmd(delete).named(&name)).await?;
            self.pass(if put == PutTemplate {
                "composable template lifecycle"
            } else {
                "legacy template lifecycle"
            });
        }
        let dest = format!("{}-copy", self.target);
        self.apply(
            Command::new(CreateIndex, &dest)
                .with(json!({"settings":{"number_of_shards":1,"number_of_replicas":0}})),
        )
        .await?;
        for (kind, body, counter) in [
            (
                Reindex,
                json!({"source":{"index":self.target},"dest":{"index":dest},"max_docs":4}),
                "created",
            ),
            (
                UpdateByQuery,
                json!({"query":{"match_all":{}},"script":{"source":"ctx._source.stage = params.stage","params":{"stage":"fixture"}},"max_docs":2}),
                "updated",
            ),
            (
                DeleteByQuery,
                json!({"query":{"term":{"sequence_i":1}},"max_docs":1}),
                "deleted",
            ),
        ] {
            let result = self.apply(self.cmd(kind).with(body)).await?;
            let id = result["task"].as_str().ok_or("async task id")?;
            let mut done = false;
            for _ in 0..150 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                let status = self.read(Inspect::Task, id).await?;
                if status["completed"] == true {
                    check(
                        status["failed"] == false
                            && status["failureCount"] == 0
                            && status["counts"][counter].as_u64().is_some_and(|n| n > 0),
                        "task counts",
                    )?;
                    done = true;
                    break;
                }
            }
            check(done, "task timeout")?;
            self.fresh().await?;
        }
        self.pass("asynchronous reindex, update and delete by query with final status");
        self.verify_remote_cancel(&dest).await?;
        for kind in [CloseIndex, OpenIndex, DeleteIndex] {
            self.apply(Command::new(kind, &dest)).await?;
        }
        self.pass("close, reopen and delete only the synthetic copy");
        Ok(())
    }
}
