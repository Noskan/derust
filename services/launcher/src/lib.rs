//! Launcher do cliente derust (docs/LAUNCHER.md).
//!
//! O `Launcher.exe` fica na pasta do jogo: baixa o manifest publicado na VPS, deixa a pasta igual
//! a ele e abre o `TMProject.exe`. O `client-update` monta o manifest e os objetos a partir da
//! pasta do pacote (`tools/global_client_data.py package`).

#![forbid(unsafe_code)]

pub mod config;
pub mod game_config;
pub mod http;
pub mod manifest;
pub mod publish;
pub mod status;
pub mod update;
