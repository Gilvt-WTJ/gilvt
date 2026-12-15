use serde::{Deserialize, Serialize};
use std::fmt;

pub type CardId = i64;
pub type ProjectId = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Todo,
    Doing,
    Done,
    Dropped,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Todo => "todo",
            Status::Doing => "doing",
            Status::Done => "done",
            Status::Dropped => "dropped",
        }
    }

    pub fn parse(s: &str) -> Option<Status> {
        Some(match s {
            "todo" => Status::Todo,
            "doing" => Status::Doing,
            "done" => Status::Done,
            "dropped" => Status::Dropped,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Task,
    Change,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Task => "task",
            Kind::Change => "change",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "task" => Kind::Task,
            "change" => Kind::Change,
            _ => return None,
        })
    }
}

/// Where a project's display name came from, highest priority first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NameSource {
    User,
    Agent,
    Readme,
    Dir,
}

impl NameSource {
    pub fn as_str(self) -> &'static str {
        match self {
            NameSource::User => "user",
            NameSource::Agent => "agent",
            NameSource::Readme => "readme",
            NameSource::Dir => "dir",
        }
    }

    pub fn parse(s: &str) -> Option<NameSource> {
        Some(match s {
            "user" => NameSource::User,
            "agent" => NameSource::Agent,
            "readme" => NameSource::Readme,
            "dir" => NameSource::Dir,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRef {
    pub agent: String,
    pub session_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoardError {
    NewerVersion,
    NotFound(CardId),
    Invalid(String),
    Sql(String),
    Io(String),
}

impl fmt::Display for BoardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BoardError::NewerVersion => write!(f, "看板由更新版本的 gilvt 写入"),
            BoardError::NotFound(id) => write!(f, "找不到卡片 {id}"),
            BoardError::Invalid(m) => write!(f, "无效的操作：{m}"),
            BoardError::Sql(m) => write!(f, "看板数据库错误：{m}"),
            BoardError::Io(m) => write!(f, "看板文件错误：{m}"),
        }
    }
}

impl std::error::Error for BoardError {}

impl From<rusqlite::Error> for BoardError {
    fn from(e: rusqlite::Error) -> Self {
        BoardError::Sql(e.to_string())
    }
}

impl From<std::io::Error> for BoardError {
    fn from(e: std::io::Error) -> Self {
        BoardError::Io(e.to_string())
    }
}
