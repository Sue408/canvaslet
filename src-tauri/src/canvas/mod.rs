//! 画布编排：读拓扑 → plan 算差额 → 执行窗口动作。

pub(crate) mod reconcile;

pub(crate) use reconcile::reconcile_canvases;
