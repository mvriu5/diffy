//! A deterministic, local handoff for fresh provider sessions. Keep complete
//! exchanges together and compact only the prefix. No second model request.
use super::*;

pub(super) const RECENT: usize = 36_000;
const OLDER: usize = 8_000;

#[derive(Default)]
pub(in crate::chat) struct Packed {
    pub recent: Vec<V>,
    pub older: Vec<V>,
    pub recent_chars: usize,
    pub condensed: usize,
    pub omitted: usize,
}

fn message(turn: &Turn, text: &str) -> V {
    let mut value = json!({"role": if turn.user { "user" } else { "assistant" }, "content": text});
    if turn.interrupted {
        value["interrupted"] = V::Bool(true);
    }
    value
}

/// Live requests are stored just before a single combined assistant response.
/// Split the response at the same UTF-8 offsets as the visible transcript.
fn chronology(turns: &[Turn]) -> Vec<(&Turn, &str)> {
    let mut parts = Vec::new();
    let mut pending = 0;
    for (index, turn) in turns.iter().enumerate() {
        if turn.user {
            if turn.sent_at.is_some() {
                continue;
            }
            for user in &turns[pending..=index] {
                parts.push((user, user.text.as_str()));
            }
        } else {
            let mut start = 0;
            for live in &turns[pending..index] {
                let at = live.sent_at.map_or(0, |v| v.0);
                let end = turn
                    .text
                    .floor_char_boundary(at.min(turn.text.len()))
                    .max(start);
                if start < end {
                    parts.push((turn, &turn.text[start..end]));
                }
                parts.push((live, live.text.as_str()));
                start = end;
            }
            if start < turn.text.len() {
                parts.push((turn, &turn.text[start..]));
            }
        }
        pending = index + 1;
    }
    for user in &turns[pending..] {
        parts.push((user, user.text.as_str()));
    }
    parts
}

impl Snapshot {
    pub(in crate::chat) fn pack(&self, previous: &[Turn], request_chars: usize) -> Packed {
        let mut packed = Packed::default();
        let mut remaining = RECENT.saturating_sub(request_chars);
        let boundary = self.compact_until.min(previous.len());
        let mut split = previous.len();
        while split > boundary {
            let mut start = split - 1;
            while start > boundary && (!previous[start].user || previous[start].sent_at.is_some()) {
                start -= 1;
            }
            // Also bound metadata costs for very many tiny messages.
            if previous.len() - start > 96 {
                break;
            }
            let cost: usize = previous[start..split]
                .iter()
                .map(|t| t.text.chars().count())
                .sum();
            if cost > remaining {
                // A single large reply must not starve the latest exchange of
                // context. Keep the request and both ends of a long answer.
                if split == previous.len() && remaining > 0 {
                    let parts = chronology(&previous[start..]);
                    let mut count = parts.len();
                    for (turn, text) in parts {
                        let limit = remaining / count;
                        let used = text.chars().count().min(limit);
                        packed
                            .recent
                            .push(message(turn, &attachments::excerpt(text, limit)));
                        packed.recent_chars += used;
                        remaining -= used;
                        count -= 1;
                    }
                    split = start;
                }
                break;
            }
            remaining -= cost;
            packed.recent_chars += cost;
            split = start;
        }
        if packed.recent.is_empty() {
            packed.recent = chronology(&previous[split..])
                .into_iter()
                .map(|(turn, text)| message(turn, text))
                .collect();
        }

        if split > 0 {
            let older = &previous[..split];
            // Preserve the original task and the most recent older exchanges.
            // Bound both payload and metadata even for years-long chats.
            let mut parts = chronology(older);
            if parts.len() > 24 {
                packed.omitted = parts.len() - 24;
                parts.drain(2..parts.len() - 22);
            }
            packed.condensed = parts.len();
            let share = OLDER / parts.len().max(1);
            packed.older = parts
                .into_iter()
                .map(|(turn, text)| message(turn, &attachments::excerpt(text, share)))
                .collect();
        }
        packed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(text: &str) -> Turn {
        Turn::request(text.into(), &[], &[])
    }

    fn answer(text: &str) -> Turn {
        let mut turn = user(text);
        turn.user = false;
        turn
    }

    #[test]
    fn live_input_is_interleaved_and_aborted_work_is_marked() {
        let mut live = user("change direction");
        live.sent_at = Some(("中".len(), 0));
        let mut reply = answer("中after");
        reply.interrupted = true;
        let packed = Snapshot::default().pack(&[user("start"), live, reply], 1);
        let texts: Vec<_> = packed
            .recent
            .iter()
            .map(|v| v["content"].as_str().unwrap())
            .collect();
        assert_eq!(texts, ["start", "中", "change direction", "after"]);
        assert_eq!(packed.recent[3]["interrupted"], true);
    }

    #[test]
    fn initial_request_survives_long_history_without_orphan_answers() {
        let mut turns = vec![];
        for i in 0..100 {
            turns.push(user(&format!("task {i}")));
            turns.push(answer(&"x".repeat(2000)));
        }
        let memory = Snapshot::default();
        let packed = memory.pack(&turns, 16_000);
        assert!(packed.recent_chars <= RECENT - 16_000);
        assert_eq!(packed.recent[0]["role"], "user");
        assert_eq!(packed.older[0]["content"], "task 0");
        assert!(packed.omitted > 0);
    }

    #[test]
    fn large_reply_keeps_recent_exchange_and_final_result() {
        let turns = [
            user("please check"),
            answer(&format!("{}result", "x".repeat(50_000))),
        ];
        let packed = Snapshot::default().pack(&turns, 16000);
        assert_eq!(packed.recent_chars, RECENT - 16000);
        assert_eq!(packed.recent[0]["content"], "please check");
        assert!(
            packed.recent[1]["content"]
                .as_str()
                .unwrap()
                .ends_with("result")
        );
    }

    #[test]
    fn forced_compaction_retains_tail_and_next_exchange() {
        let turns = [
            user("first"),
            answer(&format!("{}done", "🎨".repeat(9000))),
            user("next"),
        ];
        let memory = Snapshot {
            compact_until: 2,
            ..Default::default()
        };
        let packed = memory.pack(&turns, 50);
        assert_eq!(packed.recent.len(), 1);
        assert_eq!(packed.recent[0]["content"], "next");
        assert!(
            packed.older[1]["content"]
                .as_str()
                .unwrap()
                .ends_with("done")
        );
        assert_eq!(turns[1].text.chars().count(), 9004);
    }
}
