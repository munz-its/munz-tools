// SPDX-License-Identifier: GPL-3.0-only
//! Eine SFTP-Sitzung (ein SFTP-Tab): Hauptverbindung zum Blättern, Engine für
//! Übertragungen, Bearbeitung in VS Code.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::edit::EditManager;
use crate::sftp::{Conn, SftpHost, Verifier};
use crate::creds::Creds;
use crate::transfer::{self, ConnFactory, Direction, Engine, EngineConfig, Plan, PlanSummary, ProgressSink, SourceSpec};

pub struct SftpGroup {
    #[allow(dead_code)]
    pub id: String,
    target: Arc<Creds>,
    verifier: Arc<dyn Verifier>,
    pinned: Mutex<Option<String>>,
    main: tokio::sync::Mutex<Option<Arc<Conn>>>,
    engine: Mutex<Option<Arc<Engine>>>,
    sink: Arc<dyn ProgressSink>,
    plans: Mutex<HashMap<String, Plan>>,
    pub edits: EditManager,
}

impl SftpGroup {
    pub fn new(id: String, target: Arc<Creds>, verifier: Arc<dyn Verifier>, sink: Arc<dyn ProgressSink>) -> Arc<Self> {
        Arc::new(Self {
            edits: EditManager::new(&id),
            id,
            target,
            verifier,
            pinned: Mutex::new(None),
            main: tokio::sync::Mutex::new(None),
            engine: Mutex::new(None),
            sink,
            plans: Mutex::new(HashMap::new()),
        })
    }

    /// Hauptverbindung, bei Bedarf neu aufgebaut. Ab der zweiten Verbindung ist der
    /// Host-Key auf den der ersten festgelegt.
    pub async fn conn(&self) -> Result<Arc<Conn>, String> {
        let mut g = self.main.lock().await;
        if let Some(c) = g.as_ref() {
            if !c.is_closed() {
                return Ok(c.clone());
            }
        }
        let pinned = self.pinned.lock().unwrap().clone();
        let host = match &pinned {
            Some(fp) => SftpHost::pinned(fp.clone()),
            None => SftpHost::first(self.verifier.clone()),
        };
        let target = self.target.get()?;
        let c = Arc::new(Conn::open(host.clone(), &target).await?);
        if pinned.is_none() {
            *self.pinned.lock().unwrap() = host.presented();
        }
        *g = Some(c.clone());
        Ok(c)
    }

    fn engine(&self, cfg: EngineConfig) -> Result<Arc<Engine>, String> {
        let mut e = self.engine.lock().unwrap();
        if let Some(engine) = e.as_ref() {
            engine.set_config(cfg);
            return Ok(engine.clone());
        }
        let pinned = self.pinned.lock().unwrap().clone().ok_or_else(|| crate::i18n::tr("rust.group.noch_nicht_verbunden"))?;
        let engine = Engine::new(Arc::new(ConnFactory::new(self.target.clone(), pinned)), cfg, self.sink.clone());
        *e = Some(engine.clone());
        Ok(engine)
    }

    pub fn engine_if_started(&self) -> Option<Arc<Engine>> {
        self.engine.lock().unwrap().clone()
    }

    pub async fn plan(&self, dir: Direction, sources: Vec<SourceSpec>, dest: String) -> Result<PlanSummary, String> {
        let c = self.conn().await?;
        let plan = transfer::plan(&c, dir, sources, dest).await?;
        let id = uuid::Uuid::new_v4().to_string();
        let summary = plan.summary(&id);
        self.plans.lock().unwrap().insert(id, plan);
        Ok(summary)
    }

    pub async fn commit(
        &self,
        batch_id: &str,
        decisions: HashMap<String, String>,
        cfg: EngineConfig,
    ) -> Result<usize, String> {
        let plan = self
            .plans
            .lock()
            .unwrap()
            .remove(batch_id)
            .ok_or_else(|| crate::i18n::tr("rust.group.auftrag_unbekannt"))?;
        let c = self.conn().await?;
        let engine = self.engine(cfg)?;
        engine.commit(&c, batch_id, plan, decisions).await
    }

    pub fn discard_plan(&self, batch_id: &str) {
        self.plans.lock().unwrap().remove(batch_id);
    }

    pub async fn close(&self) {
        if let Some(e) = self.engine.lock().unwrap().take() {
            e.close();
        }
        if let Some(c) = self.main.lock().await.take() {
            c.close().await;
        }
        self.edits.close();
    }
}
