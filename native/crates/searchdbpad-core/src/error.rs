use std::fmt;

/// Public codes and messages mirror src/main/search/errors.ts. No adapter text
/// is ever stored in a CoreError, even for diagnostic formatting.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ErrorCode {
    UnsupportedCapability,
    HttpError,
    NetworkError,
    Timeout,
    ParseError,
    AuthFailed,
    Cancelled,
    InvalidRequest,
    ResourceNotFound,
    ConnectionNotFound,
    Conflict,
    PayloadTooLarge,
    RateLimited,
    OperationFailed,
}

impl ErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnsupportedCapability => "unsupported_capability",
            Self::HttpError => "http_error",
            Self::NetworkError => "network_error",
            Self::Timeout => "timeout",
            Self::ParseError => "parse_error",
            Self::AuthFailed => "auth_failed",
            Self::Cancelled => "cancelled",
            Self::InvalidRequest => "invalid_request",
            Self::ResourceNotFound => "resource_not_found",
            Self::ConnectionNotFound => "connection_not_found",
            Self::Conflict => "conflict",
            Self::PayloadTooLarge => "payload_too_large",
            Self::RateLimited => "rate_limited",
            Self::OperationFailed => "operation_failed",
        }
    }

    pub const fn message(self) -> &'static str {
        match self {
            Self::UnsupportedCapability => "当前引擎或服务器版本不支持此操作",
            Self::HttpError => "服务器请求失败，请检查请求和服务器状态",
            Self::NetworkError => "无法连接搜索引擎，请检查地址和网络",
            Self::Timeout => "请求超时，请稍后重试",
            Self::ParseError => "请求或服务器响应格式无效，请检查查询与字段格式",
            Self::AuthFailed => "认证失败，请检查用户名和密码",
            Self::Cancelled => "请求已取消",
            Self::InvalidRequest => "请求参数无效，请检查输入",
            Self::ResourceNotFound => "请求的资源或文档不存在，请刷新后重试",
            Self::ConnectionNotFound => "未找到连接，请重新选择连接",
            Self::Conflict => "数据版本冲突，请刷新后重试",
            Self::PayloadTooLarge => "请求数据过大，请减小批次或文档大小",
            Self::RateLimited => "服务器请求过于频繁，请稍后重试",
            Self::OperationFailed => "操作失败，请检查请求和服务器状态后重试",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Only application-defined operations may appear in a public error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    Connection,
    Capabilities,
    Query,
    Cancel,
    Job,
    Decode,
}

impl Operation {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Connection => "connection",
            Self::Capabilities => "capabilities",
            Self::Query => "resources.query",
            Self::Cancel => "requests.cancel",
            Self::Job => "job",
            Self::Decode => "wire.decode",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CoreError {
    code: ErrorCode,
    operation: Operation,
}

impl CoreError {
    pub const fn new(code: ErrorCode, operation: Operation) -> Self {
        Self { code, operation }
    }

    pub(crate) const fn invalid(operation: Operation) -> Self {
        Self::new(ErrorCode::InvalidRequest, operation)
    }

    pub const fn code(self) -> ErrorCode {
        self.code
    }

    pub const fn operation(self) -> Operation {
        self.operation
    }

    pub const fn message(self) -> &'static str {
        self.code.message()
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let operation = self.operation.as_str();
        write!(formatter, "{operation} [{}] {}", self.code, self.message())
    }
}

impl std::error::Error for CoreError {}
