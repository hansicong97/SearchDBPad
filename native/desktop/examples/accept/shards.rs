impl Fixture {
    async fn allocations(&self, copies: usize, primary: Option<&str>) -> Test<(String, String)> {
        for _ in 0..160 {
            let rows = self.read(Inspect::Shards, "").await?;
            let rows = rows.as_array().ok_or("shard format")?;
            if rows.len() == copies
                && rows.iter().all(|r| {
                    r["index"] == self.target && r["shard"] == "0" && r["state"] == "STARTED"
                })
            {
                let node = |role: &str| {
                    rows.iter()
                        .find(|r| r["prirep"] == role)
                        .and_then(|r| r["node"].as_str())
                        .unwrap_or_default()
                        .to_owned()
                };
                let p = node("p");
                let r = node("r");
                if matches!(p.as_str(), "fixture-one" | "fixture-two")
                    && primary.is_none_or(|expected| expected == p)
                    && (copies == 1
                        || (r != p && matches!(r.as_str(), "fixture-one" | "fixture-two")))
                {
                    return Ok((p, r));
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        Err("timed out waiting for allocation")
    }
    async fn shards(&mut self) -> Test<()> {
        use Action::*;
        let nodes = self.read(Inspect::Nodes, "").await?;
        let nodes = nodes.as_array().ok_or("nodes format")?;
        check(
            nodes.len() == 2
                && ["fixture-one", "fixture-two"]
                    .iter()
                    .all(|name| nodes.iter().any(|row| row["name"] == *name)),
            "unexpected additional nodes",
        )?;
        let (source, _) = self.allocations(1, None).await?;
        let target = if source == "fixture-one" {
            "fixture-two"
        } else {
            "fixture-one"
        };
        self.apply(self.doc(CreateDocument, "traveller", 1)).await?;
        self.fresh().await?;
        self.pass("two fixture nodes and one primary, seeded synthetic document");
        let start = Instant::now();
        let move_ack = self
            .apply(
                self.cmd(MoveShard)
                    .with(json!({"shard":0,"from_node":source,"to_node":target})),
            )
            .await?;
        self.allocations(1, Some(target)).await?;
        let elapsed = start.elapsed().as_millis();
        check(
            move_ack["acknowledged"] == true
                && self.find(0, 1).await?["hits"][0]["id"] == "traveller",
            "document after move",
        )?;
        self.pass("reroute primary, confirm new location and read back the document");
        self.apply(
            self.cmd(Settings)
                .with(json!({"index":{"number_of_replicas":1}})),
        )
        .await?;
        let (p, r) = self.allocations(2, Some(target)).await?;
        check(
            self.change(
                self.cmd(CancelAllocation)
                    .with(json!({"shard":0,"node":p,"allow_primary":false})),
            )
            .await
            .is_err(),
            "primary cancellation unexpectedly accepted",
        )?;
        self.pass("engine refused cancellation of the primary with allow_primary false");
        let ack = self
            .apply(
                self.cmd(CancelAllocation)
                    .with(json!({"shard":0,"node":r,"allow_primary":false})),
            )
            .await?;
        self.allocations(2, Some(target)).await?;
        check(
            ack["acknowledged"] == true && self.find(0, 1).await?["hits"][0]["id"] == "traveller",
            "document after replica reallocation",
        )?;
        self.measures["shards"] = json!({"nodes":2,"primaryBefore":source,"primaryAfter":target,"relocationMs":elapsed,"cancelledReplicaOn":r,"acknowledged":ack["acknowledged"],"startedAfter":2});
        self.pass("replica cancellation acknowledged, both copies started and document retained");
        Ok(())
    }
}
