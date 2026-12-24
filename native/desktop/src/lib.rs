#![deny(unsafe_code)]
//! Application services shared by the native workbench and its acceptance harness.
pub mod authority;
mod file;
mod protection;
pub mod query;
pub mod store;
pub mod transfer;

pub type Result<T> = std::result::Result<T, Failure>;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Failure {
    Busy,
    Protection,
    Format,
    Io,
    Missing,
    Duplicate,
    Invalid,
    Sensitive,
    Capacity,
    Precision,
    Changed,
    Cancelled,
    Unsupported,
    Request,
    Forbidden,
    Destination,
    Source,
    LegacyOwner,
    TransferBusy,
}

impl Failure {
    pub fn message(self) -> &'static str {
        match self {
            Self::Busy => "配置正在被另一窗口使用，请关闭该窗口后重试",
            Self::TransferBusy => "本连接有文件任务，请在底栏查看进度，等待完成或先停止任务",
            Self::Protection => "Windows 用户保护不可用或无法解密，请使用原账户或重新输入凭据",
            Self::Format => "文件格式或版本不受支持，原文件保持不变",
            Self::Io => "无法读写文件，请检查位置、权限及可用空间",
            Self::Missing => "找不到原记录，请刷新后重试",
            Self::Duplicate => "已存在同名记录，请更换名称",
            Self::Invalid => "内容无效，请检查名称、地址和字段",
            Self::Sensitive => "检测到可能的凭据，已阻止保存，请移除敏感内容",
            Self::Precision => "范围值超出安全数值精度。请核对数值，如需文本比较请用双引号包裹。",
            Self::Capacity => "超过本地记录或文件大小限制",
            Self::Changed => "数据已变化，请重新预览后再确认",
            Self::Cancelled => "已取消操作",
            Self::Request => "引擎请求失败或返回不完整，请检查连接并核对已处理数据",
            Self::Forbidden => "认证或权限不足，请核对当前连接",
            Self::Destination => "目标文件已存在，请选择新文件名",
            Self::Source => "文件内容或字段不符合所选格式，请核对出错记录",
            Self::LegacyOwner => {
                "无法匹配旧版工作台的连接，请同时选择同一套 connections.json 与 query-workbench.json 副本"
            }
            Self::Unsupported => "当前引擎不支持此操作",
        }
    }
}

impl From<std::io::Error> for Failure {
    fn from(_: std::io::Error) -> Self {
        Self::Io
    }
}
