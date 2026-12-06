use std::sync::OnceLock;

use crate::pack::ResourcePack;

pub(crate) fn shared_pack() -> &'static ResourcePack {
    static PACK: OnceLock<ResourcePack> = OnceLock::new();
    PACK.get_or_init(|| ResourcePack::load(&spm_testing::pack_path()).unwrap())
}
