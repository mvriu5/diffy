use super::*;
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Pair {
    other: u64,
    preferred: Option<u64>,
    pub seconds: u64,
    pub tests: [u32; 2],
}

impl Board {
    pub(super) fn start_comparison(
        &mut self,
        provider: String,
        model: String,
        api: Arc<api::Backend>,
        cx: &mut Context<Self>,
    ) {
        let t = &self.chat.draft;
        let Some((p, m)) = t.compare_model.clone() else {
            return;
        };
        let error = if t.mode != Mode::Agent || t.project.is_none() {
            Some("Select Agent mode and a connected repository to compare.")
        } else if provider == p && model == m {
            Some("Choose two different models.")
        } else {
            self.validate_run(t, &p).err()
        };
        if let Some(msg) = error {
            self.chat.draft.notice = msg.into();
            cx.notify();
            return;
        }
        let a = self.chat.next_id();
        let b = a + 1;
        let second = Thread {
            id: b,
            title: format!("B · {}", title(&t.prompt)),
            comparison: Some(Pair {
                other: a,
                ..Default::default()
            }),
            provider: p,
            model: m,
            mode: Mode::Agent,
            project: t.project.clone(),
            base: t.base.clone(),
            links: t.links.clone(),
            files: t.files.clone(),
            prompt: t.prompt.clone(),
            ..Thread::default()
        };
        let mut first = std::mem::take(&mut self.chat.draft);
        first.id = a;
        first.title = format!("A · {}", title(&first.prompt));
        first.comparison = Some(Pair {
            other: b,
            ..Default::default()
        });
        first.provider = provider;
        first.model = model;
        first.compare_model = None;
        first.full_access = false;
        self.launch_children(vec![first, second], api, cx);
        self.open_chat(a, cx);
    }

    pub(super) fn comparison_card(&self, t: &Thread, cx: &mut Context<Self>) -> Option<Div> {
        let pair = t.comparison.as_ref()?;
        let other = self.chat.get(pair.other)?;
        let mut card = col()
            .gap(px(7.))
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(LINE))
            .rounded(px(10.))
            .p(px(12.))
            .child(label("Compare worktrees", FG, 14.).font_weight(FontWeight::SEMIBOLD));
        if let (Some(a), Some(b)) = (&t.tree, &other.tree)
            && a.start != b.start
        {
            card = card.child(label(
                "Different starting commits · review before choosing",
                GOLD,
                12.,
            ));
        }
        let mut both = [t, other];
        both.sort_by_key(|s| s.id);
        for (i, s) in both.into_iter().enumerate() {
            let info = s.comparison.as_ref()?;
            let id = s.id;
            let peer = info.other;
            let (add, del) = s.live.summary();
            let files = s.live.file_count();
            let seconds = if s.busy {
                s.started
                    .map(|at| at.elapsed().as_secs())
                    .unwrap_or_default()
            } else {
                info.seconds
            };
            let [ok, fail] = info.tests;
            let tests = if ok + fail == 0 {
                "Tests unknown".into()
            } else {
                format!("{ok}/{} test commands passed", ok + fail)
            };
            let name = format!(
                "{} · {} / {}",
                if i == 0 { "A" } else { "B" },
                s.provider,
                if s.model.is_empty() {
                    "Default"
                } else {
                    &s.model
                }
            );
            let status = if s.busy {
                "Running"
            } else if s.needs_attention || s.outcome == Some(false) {
                "Needs attention"
            } else if s.live.loaded {
                "Ready"
            } else {
                "Awaiting diff"
            };
            card=card.child(row().gap(px(6.)).flex_wrap()
                .child(col().flex_1().min_w_0().child(label(name,FG,13.).truncate()).child(label(format!("{status} · {seconds}s · {files} files · +{add} −{del} · {tests}"),MUTED,12.).whitespace_normal()))
                .child(ghost().id(("compare-chat",i)).child("Open").on_click(cx.listener(move|b,_,_,cx|b.open_chat(id,cx))))
                .when(s.tree.is_some() && !s.busy && !t.busy && !other.busy,|el|el.child(button(if pair.preferred==Some(id){"✓ Selected"}else{"Use this"}).id(("use-worktree",i)).on_click(cx.listener(move|b,_,_,cx|{
                    for key in [id,peer]{if let Some(pair)=b.chat.get_mut(key).and_then(|s|s.comparison.as_mut()){pair.preferred=Some(id)}}
                    b.save_chat();b.open_chat(id,cx);b.open_changes(None,cx);
                })))));
        }
        Some(
            card.child(
                label(
                    "Use this opens the selected changes for review. Both branches stay intact.",
                    DIM,
                    12.,
                )
                .whitespace_normal(),
            ),
        )
    }
}
