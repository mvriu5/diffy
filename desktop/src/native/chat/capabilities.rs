use super::*;
use ai::chat_cli::Capabilities;

fn status(c: Capabilities) -> String {
    let enabled = |b| if b { "on" } else { "off" };
    format!(
        "/web {} · /subagents {} · /instructions {} · /approvals {}\nAgent only   /skills {} · /mcp {} · /browser {}\nUse /web on or /web off. /tools reset restores the restricted profile.",
        enabled(c.web),
        enabled(c.subagents),
        enabled(c.instructions),
        enabled(c.approvals),
        enabled(c.skills),
        enabled(c.mcp),
        enabled(c.browser)
    )
}

fn setting(profile: &mut Capabilities, prompt: &str, agent: bool, busy: bool) -> Option<String> {
    let mut words = prompt.split_whitespace();
    let command = words.next()?;
    let arg = words.next();
    if command == "/tools" {
        if arg == Some("reset") && words.next().is_none() && !busy {
            *profile = Default::default();
        }
        return Some(status(*profile));
    }
    let agent_only = matches!(command, "/mcp" | "/skills" | "/browser");
    let mcp = profile.mcp;
    let (flag, description) = match command {
        "/web" => (
            &mut profile.web,
            "Live web queries and source links. Search terms may leave your device.",
        ),
        "/instructions" => (
            &mut profile.instructions,
            "Use project guidance from AGENTS.md (Codex) or CLAUDE.md (Claude).",
        ),
        "/subagents" => (
            &mut profile.subagents,
            "Native provider agents may use additional tokens.",
        ),
        "/approvals" => (
            &mut profile.approvals,
            "Codex sandbox requests, Claude write prompts and native questions. Full access still takes precedence.",
        ),
        "/mcp" => (
            &mut profile.mcp,
            "Configured MCP servers can run code and access external accounts. Only connect trusted servers.",
        ),
        "/skills" => (
            &mut profile.skills,
            "Use installed skills from trusted projects. Skills may run code.",
        ),
        "/browser" => (
            &mut profile.browser,
            "Use Claude in Chrome or a configured Codex browser MCP server. The agent can interact with signed-in pages.",
        ),
        _ => return None,
    };
    if busy {
        return Some("Wait for this run to finish before changing tools.".into());
    }
    if words.next().is_some() || arg.is_none() {
        return Some(format!("{description} Use {command} on or {command} off."));
    }
    if agent_only && arg != Some("off") {
        if !agent {
            return Some("Select Agent mode in a trusted workspace to enable this tool.".into());
        }
        if command == "/browser" && !mcp {
            return Some(
                "Enable /mcp first. Browser control requires a trusted browser connector.".into(),
            );
        }
        if arg != Some("trust") {
            return Some(format!(
                "{description} This can load local customizations, including project instructions, for this chat. Send {command} trust to confirm."
            ));
        }
    }
    match arg {
        Some("on") if !agent_only => *flag = true,
        Some("trust") if agent_only => *flag = true,
        Some("off") => *flag = false,
        _ => return Some(format!("Use {command} on or {command} off.")),
    }
    let on = *flag;
    if command == "/mcp" && !on {
        profile.browser = false;
    }
    Some(if on {
        format!("{command} on · {description}")
    } else {
        format!("{command} off")
    })
}

impl Board {
    pub(super) fn native_question_card(
        &self,
        request: &Arc<ai::chat_cli::permissions::Prompt>,
        question: ai::chat_cli::permissions::Question,
        cx: &mut Context<Self>,
    ) -> Div {
        let index = question.index;
        let mut card = col()
            .flex_none()
            .gap(px(6.))
            .p(px(10.))
            .rounded(px(CARD_RADIUS))
            .border_1()
            .border_color(rgb(GOLD))
            .bg(rgb(SURFACE))
            .child(heading(request.title.clone()))
            .child(label(question.text, MUTED, 13.).whitespace_normal());
        let mut choices = col()
            .gap(px(4.))
            .id("native-question-options")
            .max_h(px(120.))
            .overflow_scroll();
        for (i, (text, description)) in question.options.into_iter().enumerate() {
            let item = request.clone();
            choices = choices.child(
                row()
                    .gap(px(6.))
                    .child(
                        button(text.clone())
                            .id(("native-option", i))
                            .on_click(cx.listener(move |b, _, _, cx| {
                                if b.conversation()
                                    .partial
                                    .permission
                                    .as_ref()
                                    .is_some_and(|p| Arc::ptr_eq(p, &item))
                                {
                                    item.select(index, &text);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(label(description, MUTED, 13.).whitespace_normal()),
            );
        }
        let item = request.clone();
        let skip = request.clone();
        card = card.child(choices);
        card.child(
            row()
                .gap(px(6.))
                .child(
                    button("Reply with draft")
                        .id("native-question-draft")
                        .on_click(cx.listener(move |b, _, _, cx| {
                            let t = b.chat_mut();
                            if t.partial
                                .permission
                                .as_ref()
                                .is_some_and(|p| Arc::ptr_eq(p, &item))
                                && item.select(index, &t.prompt)
                            {
                                t.prompt.clear();
                                b.save_chat();
                                cx.notify();
                            }
                        })),
                )
                .child(
                    button("Skip")
                        .id("native-question-skip")
                        .on_click(cx.listener(move |b, _, _, cx| {
                            if b.conversation()
                                .partial
                                .permission
                                .as_ref()
                                .is_some_and(|p| Arc::ptr_eq(p, &skip))
                            {
                                skip.answer(ai::chat_cli::permissions::Decision::Deny);
                                cx.notify();
                            }
                        })),
                ),
        )
    }

    pub(super) fn capabilities_command(&mut self, cx: &mut Context<Self>) -> bool {
        let t = self.chat_mut();
        let Some(notice) = setting(
            &mut t.capabilities,
            &t.prompt,
            t.mode == Mode::Agent,
            t.busy,
        ) else {
            return false;
        };
        t.notice = notice;
        if !t.busy {
            t.prompt.clear();
            t.menu = "";
            self.save_chat();
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_require_explicit_agent_trust_and_cannot_change_mid_run() {
        let mut c = Capabilities::default();
        assert!(setting(&mut c, "please use /web on", true, false).is_none());
        setting(&mut c, "/web on", false, true);
        setting(&mut c, "/mcp on", true, false);
        setting(&mut c, "/skills trust", false, false);
        setting(&mut c, "/browser trust", true, false);
        assert_eq!(c, Capabilities::default());
        setting(&mut c, "/web on", false, false);
        setting(&mut c, "/mcp trust", true, false);
        setting(&mut c, "/browser trust", true, false);
        assert!(c.web && c.browser && c.mcp);
        setting(&mut c, "/mcp off", true, false);
        assert!(c.web && !c.mcp && !c.browser);
        setting(&mut c, "/tools reset", true, false);
        assert_eq!(c, Capabilities::default());
    }
}
