use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::db::Database;

pub struct AppState {
    pub db: Arc<Database>,
    pub app_data_dir: PathBuf,
    pub resource_root: Option<PathBuf>,
    cancellations: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl AppState {
    pub fn new(db: Database, app_data_dir: PathBuf, resource_root: Option<PathBuf>) -> Self {
        Self {
            db: Arc::new(db),
            app_data_dir,
            resource_root,
            cancellations: Mutex::new(HashMap::new()),
        }
    }

    pub fn assets_root(&self) -> PathBuf {
        self.app_data_dir.join("assets")
    }

    pub fn user_tessdata_dir(&self) -> PathBuf {
        self.app_data_dir.join("tessdata")
    }

    pub fn register_job(&self, job_id: &str) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        if let Ok(mut map) = self.cancellations.lock() {
            map.insert(job_id.to_string(), Arc::clone(&flag));
        }
        flag
    }

    pub fn cancel_job(&self, job_id: &str) -> bool {
        if let Ok(map) = self.cancellations.lock() {
            if let Some(flag) = map.get(job_id) {
                flag.store(true, Ordering::SeqCst);
                return true;
            }
        }
        false
    }

    pub fn remove_job(&self, job_id: &str) {
        if let Ok(mut map) = self.cancellations.lock() {
            map.remove(job_id);
        }
    }
}
