//! macOS and Linux RSCode process host (launches RSCode alongside Devin Rust with bridge IPC).
use eframe::egui;
use std::{
    path::Path,
    process::{Child, Command},
};

#[derive(Default)]
pub struct Host {
    child: Option<Child>,
}

impl Host {
    pub fn is_embedded(&self) -> bool {
        false
    }

    pub fn is_running(&mut self) -> bool {
        if let Some(child) = &mut self.child {
            match child.try_wait() {
                Ok(Some(_)) => {
                    self.child = None;
                    false
                }
                _ => true,
            }
        } else {
            false
        }
    }

    pub fn launch(
        &mut self,
        bin: &Path,
        user_data: &Path,
        extensions_dir: &Path,
        folder: &Path,
        bridge_port: u16,
        bridge_token: &str,
    ) -> Result<(), String> {
        self.stop();
        let child = Command::new(bin)
            .arg("--user-data-dir")
            .arg(user_data)
            .arg("--extensions-dir")
            .arg(extensions_dir)
            .arg("--reuse-window")
            .arg(folder)
            .env("DEVIN_RUST_BRIDGE_PORT", bridge_port.to_string())
            .env("DEVIN_RUST_BRIDGE_TOKEN", bridge_token)
            .spawn()
            .map_err(|e| format!("Failed to start RSCode: {e}"))?;
        self.child = Some(child);
        Ok(())
    }

    pub fn sync_bounds(&mut self, _frame: &eframe::Frame, _ctx: &egui::Context, _rect: egui::Rect) {}

    pub fn set_visible(&mut self, _visible: bool) {}

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop();
    }
}
