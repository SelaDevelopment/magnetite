// Turns plugin UI and scoreboard records into packets.

use magnetite_command::util::parse_style;
use magnetite_jvm::wire::WireReader;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{
    BossEvent, BossEventOp, ClearTitles, ObjectiveInfo, ObjectiveMethod, ResetScore,
    ScoreNumberFormat, SetActionBarText, SetDisplayObjective, SetObjective, SetPlayerTeam,
    SetScore, SetSubtitleText, SetTitleText, SetTitlesAnimation, TeamMethod, TeamParams,
};
use magnetite_protocol::packets::play::{
    CustomReportDetailsPlay, ResourcePackPopPlay, ResourcePackPushPlay, ServerLinksPlay,
};
use magnetite_protocol::packets::{ServerLinkEntry, ServerLinkKind};
use magnetite_protocol::types::VarInt;
use magnetite_text::Component;
use uuid::Uuid;

/// UI kinds of player_send_ui.
pub(crate) mod kind {
    pub const ACTION_BAR: i32 = 0;
    pub const TITLE: i32 = 1;
    pub const SUBTITLE: i32 = 2;
    pub const TIMES: i32 = 3;
    pub const CLEAR: i32 = 4;
    pub const HEADER: i32 = 5;
    pub const FOOTER: i32 = 6;
    pub const LIST_NAME: i32 = 7;
    pub const BOSS_BAR: i32 = 8;
    pub const RESET: i32 = 9;
    pub const PACK_PUSH: i32 = 10;
    pub const PACK_POP: i32 = 11;
    pub const LINKS: i32 = 12;
    pub const REPORT_DETAILS: i32 = 13;
    pub const TAB_LIST: i32 = 14;
}

fn json(data: &[u8]) -> Component {
    Component::from_json_str(std::str::from_utf8(data).unwrap_or(""))
}

/// Packet for a kind that only concerns its player.
pub(crate) fn self_packet(k: i32, data: &[u8]) -> Option<Vec<u8>> {
    Some(match k {
        kind::ACTION_BAR => SetActionBarText { text: json(data) }.to_bytes(),
        kind::TITLE => SetTitleText { text: json(data) }.to_bytes(),
        kind::SUBTITLE => SetSubtitleText { text: json(data) }.to_bytes(),
        kind::TIMES => {
            let mut r = WireReader::new(data);
            SetTitlesAnimation {
                fade_in: r.int()?,
                stay: r.int()?,
                fade_out: r.int()?,
            }
            .to_bytes()
        }
        kind::CLEAR => ClearTitles { reset_times: false }.to_bytes(),
        kind::RESET => ClearTitles { reset_times: true }.to_bytes(),
        kind::BOSS_BAR => boss_bar(data)?.to_bytes(),
        kind::PACK_PUSH => pack_push(data)?.to_bytes(),
        kind::PACK_POP => {
            let mut r = WireReader::new(data);
            let id = match r.int()? {
                0 => None,
                _ => Some(Uuid::from_u64_pair(r.long()? as u64, r.long()? as u64)),
            };
            ResourcePackPopPlay { id }.to_bytes()
        }
        kind::LINKS => ServerLinksPlay {
            links: links(data)?,
        }
        .to_bytes(),
        kind::REPORT_DETAILS => {
            let mut r = WireReader::new(data);
            let n = r.int()?;
            let mut details = Vec::new();
            for _ in 0..n.clamp(0, 32) {
                details.push((r.str()?.to_owned(), r.str()?.to_owned()));
            }
            CustomReportDetailsPlay { details }.to_bytes()
        }
        _ => return None,
    })
}

// A resource pack offer.
fn pack_push(data: &[u8]) -> Option<ResourcePackPushPlay> {
    let mut r = WireReader::new(data);
    let id = Uuid::from_u64_pair(r.long()? as u64, r.long()? as u64);
    let url = r.str()?.to_owned();
    let hash = r.str()?.to_owned();
    let required = r.int()? != 0;
    let prompt = r.str()?;
    Some(ResourcePackPushPlay {
        id,
        url,
        hash: hash.chars().take(40).collect(),
        required,
        prompt: (!prompt.is_empty()).then(|| Component::from_json_str(prompt)),
    })
}

/// Server links.
pub(crate) fn links(data: &[u8]) -> Option<Vec<ServerLinkEntry>> {
    let mut r = WireReader::new(data);
    let n = r.int()?;
    let mut out = Vec::new();
    for _ in 0..n.clamp(0, 256) {
        let kind = r.int()?;
        let label = r.str()?;
        let url = r.str()?.to_owned();
        let kind = if kind >= 0 {
            ServerLinkKind::Known(kind)
        } else {
            ServerLinkKind::Custom(Component::from_json_str(label))
        };
        out.push(ServerLinkEntry { kind, url });
    }
    Some(out)
}

/// Text of a header, footer or list name kind.
pub(crate) fn text(data: &[u8]) -> Component {
    json(data)
}

fn boss_bar(data: &[u8]) -> Option<BossEvent> {
    let mut r = WireReader::new(data);
    let hi = r.long()? as u64;
    let lo = r.long()? as u64;
    let op = match r.int()? {
        0 => {
            let progress = r.float()?;
            let color = r.int()?;
            let overlay = r.int()?;
            let flags = r.int()? as u8;
            BossEventOp::Add {
                name: json(r.bytes()?),
                progress,
                color,
                overlay,
                flags,
            }
        }
        1 => BossEventOp::Remove,
        2 => BossEventOp::UpdateProgress(r.float()?),
        3 => BossEventOp::UpdateName(json(r.bytes()?)),
        4 => BossEventOp::UpdateStyle {
            color: r.int()?,
            overlay: r.int()?,
        },
        5 => BossEventOp::UpdateProperties(r.int()? as u8),
        _ => return None,
    };
    Some(BossEvent {
        id: Uuid::from_u64_pair(hi, lo),
        op,
    })
}

/// Team fields of a record without the death message rule.
pub(crate) fn team_params(r: &mut WireReader<'_>) -> Option<TeamParams> {
    let display_name = json(r.bytes()?);
    let prefix = json(r.bytes()?);
    let suffix = json(r.bytes()?);
    let name_tag_visibility = r.int()?;
    let collision_rule = r.int()?;
    let color = r.int()?;
    let options = r.int()? as i8;
    Some(TeamParams {
        display_name,
        prefix,
        suffix,
        name_tag_visibility,
        collision_rule,
        color: (color >= 0).then_some(VarInt(color)),
        options,
    })
}

/// Counted names of a record.
pub(crate) fn names(r: &mut WireReader<'_>) -> Option<Vec<String>> {
    let n = r.int()?;
    (0..n).map(|_| r.str().map(str::to_owned)).collect()
}

/// Objective fields of a record that clients get.
pub(crate) fn objective_info(r: &mut WireReader<'_>) -> Option<ObjectiveInfo> {
    Some(ObjectiveInfo {
        display_name: json(r.bytes()?),
        render_type: r.int()?,
        number_format: number_format(r)?,
    })
}

// A number format from its kind and its text.
fn number_format(r: &mut WireReader<'_>) -> Option<Option<ScoreNumberFormat>> {
    let (kind, text) = (r.int()?, r.str()?);
    Some(match kind {
        1 => Some(ScoreNumberFormat::Blank),
        2 => Some(ScoreNumberFormat::Fixed(json(text.as_bytes()))),
        3 => parse_style(text).map(ScoreNumberFormat::Styled),
        _ => None,
    })
}

/// The own name and number format of a score record.
pub(crate) fn score_look(
    r: &mut WireReader<'_>,
) -> Option<(Option<Component>, Option<ScoreNumberFormat>)> {
    let name = r.bytes()?;
    Some(((!name.is_empty()).then(|| json(name)), number_format(r)?))
}

/// Encoded packets for a batch of scoreboard records. Stops at the first bad record.
pub(crate) fn scoreboard_packets(ops: &[u8]) -> Vec<Vec<u8>> {
    let mut r = WireReader::new(ops);
    let mut out = Vec::new();
    while !r.is_empty() {
        match scoreboard_op(&mut r) {
            Some(p) => out.push(p),
            None => break,
        }
    }
    out
}

fn scoreboard_op(r: &mut WireReader<'_>) -> Option<Vec<u8>> {
    let op = r.int()?;
    Some(match op {
        0 | 2 => {
            let name = r.str()?.to_owned();
            let info = objective_info(r)?;
            // Clients know neither the criteria nor the update flag.
            let _ = (r.str()?, r.int()?);
            let method = if op == 0 {
                ObjectiveMethod::Add(info)
            } else {
                ObjectiveMethod::Change(info)
            };
            SetObjective { name, method }.to_bytes()
        }
        1 => SetObjective {
            name: r.str()?.to_owned(),
            method: ObjectiveMethod::Remove,
        }
        .to_bytes(),
        3 => SetDisplayObjective {
            slot: r.int()?,
            objective: r.str()?.to_owned(),
        }
        .to_bytes(),
        4 => {
            let owner = r.str()?.to_owned();
            let (objective, score) = (r.str()?.to_owned(), r.int()?);
            let (display, number_format) = score_look(r)?;
            // Clients do not know locked triggers.
            let _ = r.int()?;
            SetScore {
                owner,
                objective,
                score,
                display,
                number_format,
            }
            .to_bytes()
        }
        5 => {
            let owner = r.str()?.to_owned();
            let objective = r.str()?;
            ResetScore {
                owner,
                objective: (!objective.is_empty()).then(|| objective.to_owned()),
            }
            .to_bytes()
        }
        6 => {
            let name = r.str()?.to_owned();
            let params = team_params(r)?;
            let _ = r.int()?;
            let players = names(r)?;
            SetPlayerTeam {
                name,
                method: TeamMethod::Add(params, players),
            }
            .to_bytes()
        }
        7 => SetPlayerTeam {
            name: r.str()?.to_owned(),
            method: TeamMethod::Remove,
        }
        .to_bytes(),
        8 => {
            let name = r.str()?.to_owned();
            let params = team_params(r)?;
            let _ = r.int()?;
            SetPlayerTeam {
                name,
                method: TeamMethod::Change(params),
            }
            .to_bytes()
        }
        9 | 10 => {
            let name = r.str()?.to_owned();
            let players = names(r)?;
            let method = if op == 9 {
                TeamMethod::Join(players)
            } else {
                TeamMethod::Leave(players)
            };
            SetPlayerTeam { name, method }.to_bytes()
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_jvm::wire::WireWriter;

    #[test]
    fn titles_and_bars_decode() {
        let mut w = WireWriter::new();
        w.int(10).int(70).int(20);
        let times = self_packet(kind::TIMES, &w.finish()).unwrap();
        assert_eq!(
            times,
            SetTitlesAnimation {
                fade_in: 10,
                stay: 70,
                fade_out: 20
            }
            .to_bytes()
        );
        assert!(self_packet(kind::TIMES, &[1, 2]).is_none());
        let mut w = WireWriter::new();
        w.long(1)
            .long(2)
            .int(0)
            .int(0.5f32.to_bits() as i32)
            .int(1)
            .int(0)
            .int(0);
        w.str(r#"{"text":"Boss"}"#);
        let bar = boss_bar(&w.finish()).unwrap();
        assert_eq!(bar.id, Uuid::from_u64_pair(1, 2));
        assert!(matches!(bar.op, BossEventOp::Add { progress, .. } if progress == 0.5));
    }

    #[test]
    fn scoreboard_records_decode() {
        let mut w = WireWriter::new();
        w.int(0).str("kills").str(r#"{"text":"Kills"}"#).int(0);
        w.int(1).str("").str("dummy").int(1);
        w.int(3).int(1).str("kills");
        w.int(4).str("Steve").str("kills").int(3);
        w.str(r#"{"text":"S"}"#)
            .int(3)
            .str(r#"{"color":"red"}"#)
            .int(1);
        w.int(9).str("red").int(2).str("Steve").str("Alex");
        let packets = scoreboard_packets(&w.finish());
        let red = parse_style(r#"{"color":"red"}"#).map(ScoreNumberFormat::Styled);
        assert_eq!(packets.len(), 4);
        assert_eq!(
            packets[2],
            SetScore {
                owner: "Steve".into(),
                objective: "kills".into(),
                score: 3,
                display: Some(Component::text("S")),
                number_format: red
            }
            .to_bytes()
        );
        assert!(scoreboard_packets(&[99, 0, 0, 0]).is_empty());
    }
}
