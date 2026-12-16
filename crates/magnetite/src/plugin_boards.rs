// Shares the scoreboard of the server with the plugin API.

use crate::game::Game;
use crate::host::GameHost;
use crate::host_ops::Pending;
use crate::ui::{names, score_look, team_params};
use magnetite_command::score::{
    Change, Objective, RenderType, SLOTS, Score, Scoreboard, Team, Unseen,
};
use magnetite_command::util::nbt_to_json;
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::packets::play::{ScoreNumberFormat, TeamParams};
use magnetite_text::Component;
use std::sync::Arc;

/// Modes of the scoreboard host op.
pub(crate) mod mode {
    /// Answers what the plugin copy has not seen.
    pub const SYNC: i32 = 0;
    /// Applies scoreboard records.
    pub const WRITE: i32 = 1;
    /// Sets the criteria that objectives of plugins follow.
    pub const FOLLOW: i32 = 2;
    /// Shows the scoreboard of the server to a player or takes it away.
    pub const VIEW: i32 = 3;
}

/// Record ops of scoreboard batches.
pub(crate) mod record {
    pub const OBJECTIVE_ADD: i32 = 0;
    pub const OBJECTIVE_REMOVE: i32 = 1;
    pub const OBJECTIVE_UPDATE: i32 = 2;
    pub const DISPLAY: i32 = 3;
    pub const SCORE_SET: i32 = 4;
    pub const SCORE_RESET: i32 = 5;
    pub const TEAM_ADD: i32 = 6;
    pub const TEAM_REMOVE: i32 = 7;
    pub const TEAM_UPDATE: i32 = 8;
    pub const TEAM_JOIN: i32 = 9;
    pub const TEAM_LEAVE: i32 = 10;
    pub const CRITERIA: i32 = 11;
}

fn json(c: &Component) -> String {
    c.to_json().to_string()
}

// Writes a number format as its kind and its text.
fn write_format(w: &mut WireWriter, f: Option<&ScoreNumberFormat>) {
    match f {
        None => w.int(0).str(""),
        Some(ScoreNumberFormat::Blank) => w.int(1).str(""),
        Some(ScoreNumberFormat::Fixed(c)) => w.int(2).str(&json(c)),
        Some(ScoreNumberFormat::Styled(s)) => w.int(3).str(&nbt_to_json(s).to_string()),
    };
}

fn write_score(w: &mut WireWriter, holder: &str, objective: &str, s: &Score) {
    let shown = s.display.as_ref().map(json);
    w.int(record::SCORE_SET)
        .str(holder)
        .str(objective)
        .int(s.value)
        .str(&shown.unwrap_or_default());
    write_format(w, s.format.as_ref());
    w.int(i32::from(s.locked));
}

fn write_team(w: &mut WireWriter, t: &Team) {
    w.int(record::TEAM_ADD)
        .str(&t.name)
        .str(&json(&t.display_name))
        .str(&json(&t.prefix))
        .str(&json(&t.suffix))
        .int(t.name_tags as i32)
        .int(t.collision as i32)
        .int(t.color.map_or(-1, |c| c as i32))
        .int(i32::from(t.friendly_fire) | (i32::from(t.see_invisible) << 1))
        .int(t.death_messages as i32)
        .int(t.players.len() as i32);
    for p in &t.players {
        w.str(p);
    }
}

// Everything the plugin copy has to change.
fn write_unseen(w: &mut WireWriter, board: &Scoreboard, news: &Unseen) {
    for name in &news.objectives {
        match board.objective(name) {
            Some(o) => {
                w.int(record::OBJECTIVE_ADD)
                    .str(name)
                    .str(&json(&o.display_name))
                    .int(o.render as i32);
                write_format(w, o.format.as_ref());
                w.str(&o.criteria).int(i32::from(o.auto_update));
            }
            None => {
                w.int(record::OBJECTIVE_REMOVE).str(name);
            }
        }
    }
    for (holder, objective) in &news.scores {
        match board.get(holder, objective) {
            Some(s) => write_score(w, holder, objective, s),
            None => {
                w.int(record::SCORE_RESET).str(holder).str(objective);
            }
        }
    }
    for slot in (0..SLOTS.len()).filter(|s| news.slots & (1 << s) != 0) {
        w.int(record::DISPLAY)
            .int(slot as i32)
            .str(board.display[slot].as_deref().unwrap_or(""));
    }
    for name in &news.teams {
        match board.teams.get(name) {
            Some(t) => write_team(w, t),
            None => {
                w.int(record::TEAM_REMOVE).str(name);
            }
        }
    }
}

// Takes everything the plugin copy and the objectives of plugins have to change.
fn news(board: &mut Scoreboard) -> Vec<u8> {
    let mut w = WireWriter::new();
    let unseen = board.take_unseen();
    write_unseen(&mut w, board, &unseen);
    for (criteria, holder, change) in board.crossed.drain(..) {
        let (set, n) = match change {
            Change::Add(n) => (0, n),
            Change::Set(n) => (1, n),
        };
        w.int(record::CRITERIA).str(&criteria).str(&holder);
        w.int(set).int(n);
    }
    w.finish()
}

// The choice with an id or the first one.
fn choice(id: i32, of: usize) -> usize {
    usize::try_from(id).ok().filter(|&i| i < of).unwrap_or(0)
}

fn change_team(board: &mut Scoreboard, name: &str, p: TeamParams, deaths: i32) {
    board.modify_team(name, |t| {
        t.display_name = p.display_name;
        t.prefix = p.prefix;
        t.suffix = p.suffix;
        t.name_tags = choice(p.name_tag_visibility, 4);
        t.collision = choice(p.collision_rule, 4);
        t.color = p.color.and_then(|c| usize::try_from(c.0).ok());
        t.friendly_fire = p.options & 1 != 0;
        t.see_invisible = p.options & 2 != 0;
        t.death_messages = choice(deaths, 4);
    });
}

// Applies one record. None when it is malformed.
fn apply(board: &mut Scoreboard, r: &mut WireReader<'_>) -> Option<()> {
    match r.int()? {
        op @ (record::OBJECTIVE_ADD | record::OBJECTIVE_UPDATE) => {
            let name = r.str()?.to_owned();
            let info = crate::ui::objective_info(r)?;
            let render = if info.render_type == 1 {
                RenderType::Hearts
            } else {
                RenderType::Integer
            };
            let (criteria, auto_update) = (r.str()?.to_owned(), r.int()? != 0);
            if op == record::OBJECTIVE_ADD {
                board.add_objective(Objective {
                    name,
                    criteria,
                    display_name: info.display_name,
                    render,
                    auto_update,
                    format: info.number_format,
                });
            } else if let Some(o) = board.objectives.get_mut(&name) {
                o.render = render;
                o.auto_update = auto_update;
                o.format = info.number_format;
                board.set_display_name(&name, info.display_name);
            }
        }
        record::OBJECTIVE_REMOVE => board.remove_objective(r.str()?),
        record::DISPLAY => {
            let (slot, name) = (r.int()?, r.str()?);
            let known = name.is_empty() || board.objective(name).is_some();
            if known && let Some(slot) = usize::try_from(slot).ok().filter(|&s| s < SLOTS.len()) {
                board.set_display(slot, (!name.is_empty()).then_some(name));
            }
        }
        record::SCORE_SET => {
            let (holder, objective, value) = (r.str()?, r.str()?, r.int()?);
            let (display, format) = score_look(r)?;
            let locked = r.int()? != 0;
            if board.objective(objective).is_some() {
                board.put_score(
                    holder,
                    objective,
                    Score {
                        value,
                        locked,
                        display,
                        format,
                    },
                );
            }
        }
        record::SCORE_RESET => {
            let (holder, objective) = (r.str()?, r.str()?);
            if objective.is_empty() {
                board.reset_all(holder);
            } else {
                board.reset_one(holder, objective);
            }
        }
        op @ (record::TEAM_ADD | record::TEAM_UPDATE) => {
            let name = r.str()?;
            let (params, deaths) = (team_params(r)?, r.int()?);
            let members = if op == record::TEAM_ADD {
                board.add_team(name);
                names(r)?
            } else {
                Vec::new()
            };
            change_team(board, name, params, deaths);
            for m in members {
                board.join_team(&m, name);
            }
        }
        record::TEAM_REMOVE => board.remove_team(r.str()?),
        record::TEAM_JOIN => {
            let name = r.str()?;
            for m in names(r)? {
                board.join_team(&m, name);
            }
        }
        record::TEAM_LEAVE => {
            let name = r.str()?;
            for m in names(r)? {
                if board.team_of(&m).is_some_and(|t| t.name == name) {
                    board.leave_team(&m);
                }
            }
        }
        _ => return None,
    }
    Some(())
}

impl GameHost {
    /// Runs one scoreboard op of the plugin API.
    pub(crate) fn board_op(&self, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
        let work = match r.int().ok_or(-1)? {
            mode::SYNC => {
                let seen = r.int().ok_or(-1)?;
                let mut kept = self.board_news.lock();
                // A copy without the last answer asks again with more room.
                if kept.0 == seen {
                    let news = crate::world_access::game_mut(|g| news(&mut g.world.cmd.scoreboard));
                    let Some(news) = news.filter(|n| !n.is_empty()) else {
                        return Ok(());
                    };
                    *kept = (seen.wrapping_add(1), news);
                }
                w.int(kept.0).raw(&kept.1);
                return Ok(());
            }
            mode::WRITE => Pending::Board(r.rest().to_vec()),
            mode::FOLLOW => Pending::Follow(names(r).ok_or(-1)?),
            mode::VIEW => Pending::BoardView(r.int().ok_or(-1)?, r.int().ok_or(-1)? != 0),
            _ => return Err(-1),
        };
        self.ops.lock().pending.push(work);
        Ok(())
    }

    /// Queues scoreboard packets of a player whose change of scoreboard still waits.
    pub(crate) fn board_waits(&self, id: i32, records: &[u8]) -> bool {
        let pending = &mut self.ops.lock().pending;
        let waits = pending
            .iter()
            .any(|p| matches!(p, Pending::BoardView(who, _) if *who == id));
        if waits {
            pending.push(Pending::BoardPackets(id, records.to_vec()));
        }
        waits
    }
}

impl Game {
    /// Applies scoreboard records of plugins to the scoreboard of the server.
    pub(crate) fn apply_board(&mut self, records: &[u8]) {
        let mut r = WireReader::new(records);
        self.world.cmd.scoreboard.known(
            |board| {
                while !r.is_empty() && apply(board, &mut r).is_some() {}
            },
        );
        self.world.cmd.dirty = true;
    }

    /// Sets the criteria that objectives of plugins follow.
    pub(crate) fn follow_criteria(&mut self, names: Vec<String>) {
        self.world.cmd.scoreboard.followed = names.into_iter().collect();
    }

    /// Shows the scoreboard of the server to a player or takes it away.
    pub(crate) fn show_board(&mut self, id: i32, shown: bool) {
        self.flush_board();
        let Some(v) = self.views.get_mut(&id) else {
            return;
        };
        if v.server_board == shown {
            return;
        }
        v.server_board = shown;
        let board = &self.world.cmd.scoreboard;
        let packets = if shown {
            board.join_packets()
        } else {
            board.leave_packets()
        };
        for bytes in packets {
            v.link.send_raw(Arc::new(bytes));
        }
    }

    /// Sends the waiting scoreboard changes to everyone who sees the scoreboard of the server.
    pub(crate) fn flush_board(&mut self) {
        for b in std::mem::take(&mut self.world.cmd.scoreboard.out.all) {
            let bytes = Arc::new(b);
            for v in self.views.values().filter(|v| v.server_board) {
                v.link.send_raw(bytes.clone());
            }
        }
    }
}

#[cfg(test)]
#[path = "plugin_boards_tests.rs"]
mod tests;
