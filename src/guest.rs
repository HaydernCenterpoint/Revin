//! Revin without a Devin account: other agents and the user's own model, with nothing on screen
//! that only works after signing in to Devin.
use super::*;
use account::SettingsTab;
use std::sync::atomic::{AtomicBool, Ordering};

static GUEST: AtomicBool = AtomicBool::new(false);

/// For drawing code that does not see the app.
pub fn on() -> bool {
    GUEST.load(Ordering::Relaxed)
}

/// Wording that names Devin, and what to say without an account.
pub fn word(devin: &'static str, plain: &'static str) -> &'static str {
    if on() { plain } else { devin }
}

/// Settings pages about Devin and its cloud.
pub fn devin_page(tab: SettingsTab) -> bool {
    matches!(
        tab,
        SettingsTab::Phone | SettingsTab::Organization | SettingsTab::Directory | SettingsTab::Automations
    )
}

/// Screens that show or need Devin.
pub fn devin_view(view: View) -> bool {
    matches!(view, View::Security | View::Wiki | View::Apps | View::Tools)
}

impl App {
    pub fn guest(&self) -> bool {
        self.prefs.aicore_only && !self.auth.is_ready() && !cloud::api::configured()
    }

    pub(super) fn continue_as_guest(&mut self) {
        self.prefs.choose_workspace = false;
        self.desktop.agent_store.chooser = false;
        self.prefs.aicore_only = true;
        self.save_prefs();
        self.pick_guest_agent();
        self.goto_view(View::Sessions);
        self.focus_prompt = true;
    }

    pub(crate) fn enter_workspace(&mut self, target: SendTarget, agent: &str) {
        if self.chatting { self.open_new(); }
        self.desktop.agent_store.chooser = false;
        self.prefs.choose_workspace = false;
        self.prefs.aicore_only = !agent.is_empty();
        self.prefs.selected_acp_agent = agent.into();
        self.set_send_target(target);
        self.notice.clear();
        self.goto_view(View::Sessions);
        self.focus_prompt = true;
    }

    /// Back to the welcome screen, which offers the ways to sign in.
    pub(super) fn end_guest(&mut self) {
        self.prefs.aicore_only = false;
        self.save_prefs();
    }

    /// Where a guest finds what others have on the tools page.
    pub(super) fn guest_tools(tab: tools_view::ToolsTab) -> SettingsTab {
        use tools_view::ToolsTab as Tools;
        match tab {
            Tools::Models => SettingsTab::Harness,
            Tools::Account => SettingsTab::Analytics,
            _ => SettingsTab::Connections,
        }
    }

    /// Without an account a new session never starts with Devin: it uses another agent when there is
    /// one, and otherwise the user's own model.
    pub(super) fn pick_guest_agent(&mut self) {
        GUEST.store(self.guest(), Ordering::Relaxed);
        if self.choosing_workspace() { return; }
        let checking = matches!(self.auth, agent::Auth::Checking(_));
        if self.guest() && !checking {
            // Devin IDE and the tools page belong to Devin.
            self.ide.engine = ide::IdeEngine::BuiltIn;
            if devin_view(self.view) {
                self.goto_view(View::Sessions);
            }
        }
        if !self.guest() || checking || self.send_target() == SendTarget::Aicore || !self.prefs.selected_acp_agent.is_empty() {
            return;
        }
        let found = self.desktop.acp_agents.iter().find(|agent| agent.available).map(|agent| agent.id.clone());
        let target = if found.is_some() { SendTarget::Local } else { SendTarget::Aicore };
        if let Some(id) = found {
            self.prefs.selected_acp_agent = id;
        }
        self.set_send_target(target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guests_never_reach_the_tools_page() {
        use tools_view::ToolsTab as Tools;
        for tab in [Tools::Mcp, Tools::Models, Tools::Rules, Tools::Skills, Tools::RulesSkills, Tools::Plugins, Tools::Account] {
            assert!(!devin_page(App::guest_tools(tab)));
        }
    }

    #[test]
    fn only_pages_about_devin_are_left_out() {
        for tab in [SettingsTab::Phone, SettingsTab::Organization, SettingsTab::Directory, SettingsTab::Automations] {
            assert!(devin_page(tab));
        }
        for tab in [
            SettingsTab::Account,
            SettingsTab::Appearance,
            SettingsTab::Memory,
            SettingsTab::Analytics,
            SettingsTab::Harness,
            SettingsTab::Connections,
        ] {
            assert!(!devin_page(tab));
        }
        assert!(devin_view(View::Wiki) && !devin_view(View::Bots) && !devin_view(View::Review));
    }
}
