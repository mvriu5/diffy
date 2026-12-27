use super::*;
impl Board {
    pub(crate) fn init_fields(&mut self, cx: &mut Context<Self>) {
        for (field, placeholder, multiline) in FIELDS {
            let entity = cx.new(|cx| {
                let mut t = textfield::TextField::new(placeholder, multiline, cx);
                if field == Field::Comment {
                    t = t.tab_stop();
                }
                t.plain = matches!(field, Field::Prompt | Field::Palette);
                t.chat_prompt = field == Field::Prompt;
                t.max_height = matches!(
                    field,
                    Field::Body | Field::Prompt | Field::CommitMessage | Field::AgentSummary
                )
                .then_some(px(200.));
                t.min_height = match field {
                    Field::Body | Field::Comment | Field::CommitMessage => 120.,
                    Field::Summary | Field::AgentSummary => 96.,
                    Field::Prompt => chat::PROMPT_HEIGHT,
                    _ => 72.,
                };
                t
            });
            cx.observe(&entity, move |b, e, cx| {
                let text = e.read(cx).text().to_owned();
                if *b.slot(field) != text {
                    *b.slot(field) = text;
                    b.field_changed(field, cx);
                    cx.notify()
                }
            })
            .detach();
            self.fields.insert(field, entity);
        }
    }
    pub(crate) fn slot(&mut self, field: Field) -> &mut String {
        match field {
            Field::Palette => &mut self.palette.query,
            Field::Prompt => &mut self.chat_mut().prompt,
            Field::ChatTitle => &mut self.chat.rename,
            Field::FindTurn => &mut self.chat_mut().tools.query,
            Field::CardValue => &mut self.chat_mut().tools.input,
            Field::ChatFilter => &mut self.chat.rail.query,
            Field::ChatSearch => &mut self.chat_mut().search,
            Field::CommitMessage => &mut self.chat_mut().commit_message,
            Field::GitMessage => &mut self.chat_mut().message,
            Field::BaseBranch => &mut self.chat_mut().base,
            Field::RepoName => &mut self.chat.repo_name,
            Field::DockerImage => &mut self.docker.image,
            Field::DockerFilter => &mut self.docker.filter,
            Field::HatchName => &mut self.docker.resource,
            Field::HatchPath => &mut self.docker.directory,
            Field::NotesSearch => &mut self.notes.query,
            Field::SettingsSearch => &mut self.settings_search.query,
            Field::DiffSearch => &mut self.tabs.review_mut().search.query,
            Field::Title => &mut self.form.title,
            Field::Body => &mut self.form.body,
            Field::Comment => &mut self.comment.body,
            Field::AgentSummary => &mut self.chat_mut().review_summary,
            Field::Summary => &mut self.tabs.review_mut().summary,
            Field::Note => &mut self.tabs.review_mut().note,
            Field::Blocker => match self.edits.open.as_mut() {
                Some(e) => &mut e.query,
                None => &mut self.scratch,
            },
            Field::ReviewerSearch => &mut self.edits.reviewer_query,
            Field::IssueBlocker => &mut self.form.blocked_query,
        }
    }
    pub(crate) fn field_changed(&mut self, field: Field, cx: &mut Context<Self>) {
        if field == Field::Prompt {
            self.chat_mut().typed();
            self.index_chat_files(cx);
        }
        match field {
            Field::AgentSummary => self.save_chat(),
            Field::Palette => self.filter_palette(),
            Field::SettingsSearch => self.settings_search.changed(),
            Field::CommitMessage => self.chat_mut().edit_commit_message(),
            Field::Prompt if self.chat_mut().can_pick_context() => {
                self.chat_mut().prompt.pop();
                self.chat_mut().search.clear();
                self.chat_mut().menu = "context";
                self.autofocus = Some(Field::ChatSearch);
            }
            Field::Blocker => {
                if let Some(e) = self.edits.open.as_mut() {
                    e.loaded = None;
                    self.load_editor(cx)
                }
            }
            Field::IssueBlocker => self.search_blockers(cx),
            Field::FindTurn => self.chat_mut().find_turn(0),
            Field::ChatFilter => self.reset_rail_scroll(),
            #[cfg(windows)]
            Field::CardValue => {
                let key = self.chat_mut().tools.editing.clone();
                self.refresh_card_style(&key)
            }
            Field::DiffSearch => self.search_diff(cx),
            _ => {}
        }
    }
}
