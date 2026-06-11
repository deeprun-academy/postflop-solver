//! In-memory registries for built games and solve jobs.
//!
//! For local use, everything lives in process memory. Each game is wrapped in
//! its own mutex so a long-running solve does not block access to other games.

use crate::models::{BuildGameRequest, JobStatus};
use postflop_solver::{ActionTree, PostFlopGame};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use uuid::Uuid;

/// A game and whether its memory has been allocated for solving.
pub struct GameEntry {
    pub game: PostFlopGame,
    pub allocated: bool,
    /// The request used to build this game, kept so it can be re-exported
    /// (e.g. as a PIO config).
    pub request: BuildGameRequest,
}

pub type SharedGame = Arc<Mutex<GameEntry>>;
pub type SharedJob = Arc<Mutex<JobStatus>>;
pub type SharedTree = Arc<Mutex<ActionTree>>;

/// Application state shared across all request handlers.
pub struct AppState {
    games: Mutex<HashMap<Uuid, SharedGame>>,
    jobs: Mutex<HashMap<Uuid, SharedJob>>,
    trees: Mutex<HashMap<Uuid, SharedTree>>,
    /// Directory where exported output files are written.
    pub output_dir: PathBuf,
}

/// Lock a mutex, recovering the inner value if it was poisoned by a panic.
pub fn lock_ignore_poison<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl AppState {
    pub fn new(output_dir: PathBuf) -> Self {
        Self {
            games: Mutex::new(HashMap::new()),
            jobs: Mutex::new(HashMap::new()),
            trees: Mutex::new(HashMap::new()),
            output_dir,
        }
    }

    pub fn insert_game(&self, game: PostFlopGame, request: BuildGameRequest) -> Uuid {
        let id = Uuid::new_v4();
        let entry = Arc::new(Mutex::new(GameEntry {
            game,
            allocated: false,
            request,
        }));
        lock_ignore_poison(&self.games).insert(id, entry);
        id
    }

    pub fn get_game(&self, id: &Uuid) -> Option<SharedGame> {
        lock_ignore_poison(&self.games).get(id).cloned()
    }

    /// Remove a game, freeing its memory. Returns true if it existed.
    pub fn remove_game(&self, id: &Uuid) -> bool {
        lock_ignore_poison(&self.games).remove(id).is_some()
    }

    pub fn insert_job(&self, status: JobStatus) -> SharedJob {
        let id = Uuid::parse_str(&status.job_id).expect("job_id is a valid uuid");
        let job = Arc::new(Mutex::new(status));
        lock_ignore_poison(&self.jobs).insert(id, job.clone());
        job
    }

    pub fn get_job(&self, id: &Uuid) -> Option<SharedJob> {
        lock_ignore_poison(&self.jobs).get(id).cloned()
    }

    /// Remove a job record. Returns true if it existed.
    pub fn remove_job(&self, id: &Uuid) -> bool {
        lock_ignore_poison(&self.jobs).remove(id).is_some()
    }

    pub fn insert_tree(&self, tree: ActionTree) -> Uuid {
        let id = Uuid::new_v4();
        lock_ignore_poison(&self.trees).insert(id, Arc::new(Mutex::new(tree)));
        id
    }

    pub fn get_tree(&self, id: &Uuid) -> Option<SharedTree> {
        lock_ignore_poison(&self.trees).get(id).cloned()
    }

    /// Remove a tree. Returns true if it existed.
    pub fn remove_tree(&self, id: &Uuid) -> bool {
        lock_ignore_poison(&self.trees).remove(id).is_some()
    }
}
