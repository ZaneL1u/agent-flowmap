use std::fmt;

/// 流程图不合法（一次列全），或者一个操作被拒绝（文字直接给 Agent 或人看）。
#[derive(Debug)]
pub enum Error {
    Map(Vec<String>),
    Refused(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub fn refuse<T>(s: impl Into<String>) -> Result<T> {
    Err(Error::Refused(s.into()))
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Map(v) => {
                write!(f, "流程不合法：")?;
                v.iter().try_for_each(|x| write!(f, "\n- {x}"))
            }
            Error::Refused(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Refused(format!("读写文件出错：{e}"))
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Refused(format!("JSON 出错：{e}"))
    }
}
