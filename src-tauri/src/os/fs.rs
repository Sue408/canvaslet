//! 文件系统元数据原语（OS 接口层）：符号链接 / 联接点（重解析点）判断。

use std::fs::Metadata;
use std::os::windows::fs::MetadataExt;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// 是否符号链接 / 联接点 / 其它重解析点。
pub(crate) fn is_reparse_point(meta: &Metadata) -> bool {
    meta.file_type().is_symlink() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}
