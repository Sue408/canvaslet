//! 文件系统元数据原语（OS 接口层）：符号链接 / 联接点（重解析点）判断与展示路径转换。

use std::fs::Metadata;
use std::os::windows::fs::MetadataExt;
use std::path::Path;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// 是否符号链接 / 联接点 / 其它重解析点。
pub(crate) fn is_reparse_point(meta: &Metadata) -> bool {
    meta.file_type().is_symlink() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

/// 展示用路径：去掉 `\\?\` 逐字前缀，`\\?\UNC\srv\share` → `\\srv\share`。
pub(crate) fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        text.into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_path_strips_verbatim_prefix() {
        assert_eq!(
            display_path(Path::new(r"\\?\D:\Apps\Canvaslet\sets\alpha")),
            r"D:\Apps\Canvaslet\sets\alpha"
        );
        assert_eq!(
            display_path(Path::new(r"\\?\UNC\server\share\sets\alpha")),
            r"\\server\share\sets\alpha"
        );
        assert_eq!(
            display_path(Path::new(r"D:\Apps\Canvaslet\sets\alpha")),
            r"D:\Apps\Canvaslet\sets\alpha"
        );
    }
}
