//! bitnet.cpp is a llama.cpp fork with its own kernels. It needs its own
//! `llama-server` build; stock llama.cpp is never used in its place.
use super::llamacpp::LlamaServer;
use std::path::PathBuf;

pub fn backend(binary: PathBuf, threads: usize) -> LlamaServer {
    LlamaServer {
        binary,
        threads,
        extra_args: &[],
    }
}
