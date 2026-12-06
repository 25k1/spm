#![allow(dead_code)]

use std::sync::{Arc, OnceLock};

use spm::{Engine, Resources};

pub(crate) fn resources() -> Arc<Resources> {
    static SHARED: OnceLock<Arc<Resources>> = OnceLock::new();
    Arc::clone(SHARED.get_or_init(|| Resources::load(&spm_testing::pack_path()).unwrap()))
}

pub(crate) fn engine() -> Engine {
    Engine::new(resources())
}
