//! What the board views share: a linked session's live dot and a project's colour (its own `#rrggbb`, else the
//! theme accents rotated by id).

use gilvt_board::ProjectId;
use gpui::Hsla;

use crate::workspace::marks::Mark;

/// The live state of an agent session working on a station (the sidebar's colors).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentDot {
    Idle,
    Running,
    NeedsYou,
    Error,
    Done,
}

impl AgentDot {
    pub fn from_mark(mark: Option<Mark>) -> Self {
        match mark {
            None => AgentDot::Idle,
            Some(Mark::Running) => AgentDot::Running,
            Some(Mark::NeedsYou) => AgentDot::NeedsYou,
            Some(Mark::Error) => AgentDot::Error,
            Some(Mark::Done) => AgentDot::Done,
        }
    }

    pub fn mark(self) -> Option<Mark> {
        match self {
            AgentDot::Idle => None,
            AgentDot::Running => Some(Mark::Running),
            AgentDot::NeedsYou => Some(Mark::NeedsYou),
            AgentDot::Error => Some(Mark::Error),
            AgentDot::Done => Some(Mark::Done),
        }
    }
}

/// The colour without accents.
pub const GREY: Hsla = Hsla { h: 0., s: 0., l: 0.55, a: 1. };

pub(crate) fn accent_for(id: ProjectId, accents: &[Hsla]) -> Hsla {
    if accents.is_empty() {
        return GREY;
    }
    accents[(id - 1).rem_euclid(accents.len() as i64) as usize]
}

/// `#rrggbb` (a project's own color).
pub(crate) fn parse_hex(s: &str) -> Option<Hsla> {
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok().map(|v| gpui::rgb(v).into())
}
