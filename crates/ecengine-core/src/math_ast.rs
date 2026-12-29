//! Pure-Rust WYSIWYG Math AST, structural cursor engine, Mathway/MathLive shortcuts,
//! interactive matrices, logarithms with base, definite/indefinite integrals,
//! and lossless LaTeX round-trip parser/serializer for the GPUI Equation Editor.

use crate::math::normalize_latex;

/// A horizontal sequence of visual math nodes (root expression or any nested slot).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MathRow {
    pub nodes: Vec<MathNode>,
}

impl MathRow {
    pub fn empty() -> Self {
        Self { nodes: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// Matrix / piecewise delimiter environment kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatrixKind {
    /// `[ ... ]` (`\begin{bmatrix}`)
    Bracket,
    /// `( ... )` (`\begin{pmatrix}`)
    Paren,
    /// `| ... |` determinant (`\begin{vmatrix}`)
    Det,
    /// `{ ...` piecewise (`\begin{cases}`)
    Cases,
}

impl MatrixKind {
    pub fn env_name(self) -> &'static str {
        match self {
            Self::Bracket => "bmatrix",
            Self::Paren => "pmatrix",
            Self::Det => "vmatrix",
            Self::Cases => "cases",
        }
    }

    pub fn delims(self) -> (&'static str, &'static str) {
        match self {
            Self::Bracket => ("[", "]"),
            Self::Paren => ("(", ")"),
            Self::Det => ("|", "|"),
            Self::Cases => ("{", ""),
        }
    }
}

/// Accent wrapper kind (`\vec{x}`, `\hat{u}`, `\overline{z}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccentKind {
    Vec,
    Hat,
    Overline,
}

impl AccentKind {
    pub fn latex_cmd(self) -> &'static str {
        match self {
            Self::Vec => r"\vec",
            Self::Hat => r"\hat",
            Self::Overline => r"\overline",
        }
    }

    pub fn mark(self) -> &'static str {
        match self {
            Self::Vec => "→",
            Self::Hat => "^",
            Self::Overline => "¯",
        }
    }
}

/// Visual math AST node rendered directly by the GPUI WYSIWYG Math Editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MathNode {
    /// Character, digit, variable, Greek symbol, operator, or function name (`sin`, `ln`, etc.).
    Symbol {
        display: String,
        latex: String,
        is_operator: bool,
    },
    /// Visual stacked fraction: `num` over horizontal rule over `den`.
    Frac { num: MathRow, den: MathRow },
    /// Raised superscript slot (with optional editable base box when inserted standalone).
    Sup {
        base: Option<MathRow>,
        exp: MathRow,
    },
    /// Lowered subscript slot (with optional editable base box when inserted standalone).
    Sub {
        base: Option<MathRow>,
        sub: MathRow,
    },
    /// Radical with optional nth-root index and radicand under vinculum.
    Sqrt {
        index: Option<MathRow>,
        radicand: MathRow,
    },
    /// Stretchy paired delimiters: `( ... )`, `[ ... ]`, `{ ... }`, `| ... |`.
    Parens {
        open: String,
        close: String,
        open_latex: String,
        close_latex: String,
        body: MathRow,
    },
    /// Big operator (`∫`, `∮`, `∑`, `∏`, `lim`) with optional lower/upper limit slots.
    BigOp {
        display: String,
        latex: String,
        lower: Option<MathRow>,
        upper: Option<MathRow>,
    },
    /// Logarithm with custom base: `log_{base}(arg)`.
    LogBase { base: MathRow, arg: MathRow },
    /// Interactive matrix or piecewise cases block with editable `(r, c)` cells.
    Matrix {
        kind: MatrixKind,
        rows: Vec<Vec<MathRow>>,
    },
    /// Vector / hat / overline accent over a sub-expression.
    Accent { kind: AccentKind, body: MathRow },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotKind {
    FracNum,
    FracDen,
    SupBase,
    SupExp,
    SubBase,
    SubIdx,
    SqrtIndex,
    SqrtRadicand,
    ParensBody,
    BigOpLower,
    BigOpUpper,
    LogBase,
    LogArg,
    MatrixCell(usize, usize),
    AccentBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathStep {
    pub node_idx: usize,
    pub slot: SlotKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MathCursor {
    pub path: Vec<PathStep>,
    pub offset: usize,
}

/// Stateful WYSIWYG math document with structural cursor & inline `\command` mode.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MathEditorDoc {
    pub root: MathRow,
    pub cursor: MathCursor,
    /// When the user types `\`, captures command letters (`alpha`, `frac`, `sqrt`, ...)
    /// until `Space` / `Enter` / `Tab` commits it.
    pub cmd_buf: Option<String>,
}

impl MathEditorDoc {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses existing LaTeX into a live editable WYSIWYG AST and places the cursor at the end.
    pub fn from_latex(raw: &str) -> Self {
        let trimmed = raw.trim();
        let unwrapped = if trimmed.starts_with("$$") && trimmed.ends_with("$$") && trimmed.len() >= 4
        {
            &trimmed[2..trimmed.len() - 2]
        } else if trimmed.starts_with('$') && trimmed.ends_with('$') && trimmed.len() >= 2 {
            &trimmed[1..trimmed.len() - 1]
        } else {
            trimmed
        };
        let root = parse_latex_to_row(unwrapped);
        let offset = root.nodes.len();
        Self {
            root,
            cursor: MathCursor {
                path: Vec::new(),
                offset,
            },
            cmd_buf: None,
        }
    }

    /// Serializes the AST to clean standard LaTeX (ready for Typst/MiTeX/KaTeX and SQLite).
    pub fn to_latex(&self) -> String {
        serialize_row_to_latex(&self.root)
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_empty() && self.cmd_buf.is_none()
    }

    pub fn clear(&mut self) {
        self.root.nodes.clear();
        self.cursor = MathCursor::default();
        self.cmd_buf = None;
    }

    pub fn set_cursor(&mut self, path: Vec<PathStep>, offset: usize) {
        self.commit_cmd_if_any();
        self.cursor.path = path;
        let max_off = self.active_row().nodes.len();
        self.cursor.offset = offset.min(max_off);
    }

    pub fn active_row(&self) -> &MathRow {
        row_at_path(&self.root, &self.cursor.path).unwrap_or(&self.root)
    }

    fn active_row_mut(&mut self) -> &mut MathRow {
        let path = self.cursor.path.clone();
        if row_at_path(&self.root, &path).is_some() {
            row_at_path_mut(&mut self.root, &path).unwrap()
        } else {
            self.cursor.path.clear();
            self.cursor.offset = self.root.nodes.len();
            &mut self.root
        }
    }

    /// Returns `true` when the cursor is currently inside any cell of a `Matrix` node.
    pub fn cursor_in_matrix(&self) -> bool {
        self.cursor
            .path
            .iter()
            .any(|s| matches!(s.slot, SlotKind::MatrixCell(_, _)))
    }

    /// Finds the deepest ancestor matrix path `(path_to_matrix_parent, node_idx, cur_r, cur_c)`.
    fn enclosing_matrix_loc(&self) -> Option<(usize, usize, usize, usize)> {
        for (depth, step) in self.cursor.path.iter().enumerate().rev() {
            if let SlotKind::MatrixCell(r, c) = step.slot {
                return Some((depth, step.node_idx, r, c));
            }
        }
        None
    }

    // ── Text & Shortcut Input ────────────────────────────────────────────────

    pub fn insert_char(&mut self, ch: char) {
        // Inline `\command` mode
        if let Some(ref mut buf) = self.cmd_buf {
            if ch.is_ascii_alphabetic() {
                buf.push(ch);
                return;
            }
            let cmd = self.cmd_buf.take().unwrap_or_default();
            if !cmd.is_empty() {
                self.execute_latex_command(&cmd);
            }
            if ch == ' ' {
                return;
            }
        }

        match ch {
            '\\' => {
                self.cmd_buf = Some(String::new());
            }
            '/' => self.insert_fraction_from_preceding(),
            '^' => self.insert_superscript(),
            '_' => self.insert_subscript(),
            '(' => self.insert_parens("(", ")", r"\left(", r"\right)"),
            '[' => self.insert_parens("[", "]", r"\left[", r"\right]"),
            '{' => self.insert_parens("{", "}", r"\left\{", r"\right\}"),
            '|' => self.insert_parens("|", "|", r"\left|", r"\right|"),
            ')' | ']' | '}' => {
                if let Some(last) = self.cursor.path.last() {
                    if last.slot == SlotKind::ParensBody || last.slot == SlotKind::LogArg {
                        let parent_idx = last.node_idx;
                        self.cursor.path.pop();
                        self.cursor.offset = parent_idx + 1;
                        return;
                    }
                }
                self.insert_symbol(ch.to_string(), ch.to_string(), false);
            }
            ' ' => {
                self.insert_symbol(" ", r"\ ", false);
            }
            _ => {
                if self.try_two_char_shortcut(ch) {
                    return;
                }
                let (display, latex, is_op) = match ch {
                    '*' => ("·".to_string(), r"\cdot ".to_string(), true),
                    '-' => ("−".to_string(), "-".to_string(), true),
                    '+' | '=' | '<' | '>' => (ch.to_string(), ch.to_string(), true),
                    _ => (ch.to_string(), ch.to_string(), false),
                };
                self.insert_symbol(display, latex, is_op);
            }
        }
    }

    fn try_two_char_shortcut(&mut self, next_ch: char) -> bool {
        let off = self.cursor.offset;
        if off == 0 {
            return false;
        }
        let prev_latex = {
            let row = self.active_row();
            match row.nodes.get(off - 1) {
                Some(MathNode::Symbol { latex, .. }) => latex.trim().to_string(),
                _ => return false,
            }
        };
        let replacement: Option<(&str, &str)> = match (prev_latex.as_str(), next_ch) {
            ("<", '=') => Some(("≤", r"\leq ")),
            (">", '=') => Some(("≥", r"\geq ")),
            ("!", '=') => Some(("≠", r"\neq ")),
            ("+", '-') => Some(("±", r"\pm ")),
            ("-", '>') => Some(("→", r"\to ")),
            ("<", '-') => Some(("←", r"\leftarrow ")),
            ("~", '=') => Some(("≈", r"\approx ")),
            _ => None,
        };
        if let Some((disp, tex)) = replacement {
            let row = self.active_row_mut();
            row.nodes[off - 1] = MathNode::Symbol {
                display: disp.to_string(),
                latex: tex.to_string(),
                is_operator: true,
            };
            true
        } else {
            false
        }
    }

    pub fn commit_cmd_if_any(&mut self) -> bool {
        if let Some(cmd) = self.cmd_buf.take() {
            if !cmd.is_empty() {
                self.execute_latex_command(&cmd);
            }
            true
        } else {
            false
        }
    }

    pub fn insert_symbol(
        &mut self,
        display: impl Into<String>,
        latex: impl Into<String>,
        is_operator: bool,
    ) {
        self.commit_cmd_if_any();
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        let idx = off.min(row.nodes.len());
        row.nodes.insert(
            idx,
            MathNode::Symbol {
                display: display.into(),
                latex: latex.into(),
                is_operator,
            },
        );
        self.cursor.offset = idx + 1;
    }

    /// Inserts a visual fraction, lifting the preceding contiguous term into the numerator.
    pub fn insert_fraction_from_preceding(&mut self) {
        self.commit_cmd_if_any();
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        let idx = off.min(row.nodes.len());

        let mut start = idx;
        while start > 0 {
            match &row.nodes[start - 1] {
                MathNode::Symbol {
                    display,
                    is_operator,
                    ..
                } if !*is_operator
                    && display.trim() != ""
                    && !matches!(display.as_str(), "," | ";" | ":") =>
                {
                    start -= 1;
                }
                MathNode::Sup { .. }
                | MathNode::Sub { .. }
                | MathNode::Parens { .. }
                | MathNode::Sqrt { .. }
                | MathNode::Accent { .. } => {
                    start -= 1;
                }
                _ => break,
            }
        }

        let num_nodes: Vec<MathNode> = row.nodes.drain(start..idx).collect();
        let enter_den = !num_nodes.is_empty();
        row.nodes.insert(
            start,
            MathNode::Frac {
                num: MathRow { nodes: num_nodes },
                den: MathRow::empty(),
            },
        );
        self.cursor.path.push(PathStep {
            node_idx: start,
            slot: if enter_den {
                SlotKind::FracDen
            } else {
                SlotKind::FracNum
            },
        });
        self.cursor.offset = 0;
    }

    /// Inserts an empty fraction `□ / □` with cursor in the numerator.
    pub fn insert_empty_fraction(&mut self) {
        self.commit_cmd_if_any();
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        let idx = off.min(row.nodes.len());
        row.nodes.insert(
            idx,
            MathNode::Frac {
                num: MathRow::empty(),
                den: MathRow::empty(),
            },
        );
        self.cursor.path.push(PathStep {
            node_idx: idx,
            slot: SlotKind::FracNum,
        });
        self.cursor.offset = 0;
    }

    pub fn insert_superscript(&mut self) {
        self.commit_cmd_if_any();
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        let idx = off.min(row.nodes.len());
        let needs_base = !has_preceding_base(&row.nodes, idx);
        row.nodes.insert(
            idx,
            MathNode::Sup {
                base: needs_base.then(MathRow::empty),
                exp: MathRow::empty(),
            },
        );
        self.cursor.path.push(PathStep {
            node_idx: idx,
            slot: if needs_base {
                SlotKind::SupBase
            } else {
                SlotKind::SupExp
            },
        });
        self.cursor.offset = 0;
    }

    pub fn insert_preset_superscript(&mut self, disp: &str, tex: &str) {
        self.commit_cmd_if_any();
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        let idx = off.min(row.nodes.len());
        row.nodes.insert(
            idx,
            MathNode::Sup {
                base: None,
                exp: MathRow {
                    nodes: vec![MathNode::Symbol {
                        display: disp.to_string(),
                        latex: tex.to_string(),
                        is_operator: false,
                    }],
                },
            },
        );
        self.cursor.offset = idx + 1;
    }

    pub fn insert_squared(&mut self) {
        self.insert_preset_superscript("2", "2");
    }

    pub fn insert_subscript(&mut self) {
        self.commit_cmd_if_any();
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        let idx = off.min(row.nodes.len());
        let needs_base = !has_preceding_base(&row.nodes, idx);
        row.nodes.insert(
            idx,
            MathNode::Sub {
                base: needs_base.then(MathRow::empty),
                sub: MathRow::empty(),
            },
        );
        self.cursor.path.push(PathStep {
            node_idx: idx,
            slot: if needs_base {
                SlotKind::SubBase
            } else {
                SlotKind::SubIdx
            },
        });
        self.cursor.offset = 0;
    }

    pub fn insert_sqrt(&mut self, with_index: bool) {
        self.commit_cmd_if_any();
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        let idx = off.min(row.nodes.len());
        row.nodes.insert(
            idx,
            MathNode::Sqrt {
                index: with_index.then(MathRow::empty),
                radicand: MathRow::empty(),
            },
        );
        self.cursor.path.push(PathStep {
            node_idx: idx,
            slot: if with_index {
                SlotKind::SqrtIndex
            } else {
                SlotKind::SqrtRadicand
            },
        });
        self.cursor.offset = 0;
    }

    pub fn insert_parens(
        &mut self,
        open: impl Into<String>,
        close: impl Into<String>,
        open_latex: impl Into<String>,
        close_latex: impl Into<String>,
    ) {
        self.commit_cmd_if_any();
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        let idx = off.min(row.nodes.len());
        row.nodes.insert(
            idx,
            MathNode::Parens {
                open: open.into(),
                close: close.into(),
                open_latex: open_latex.into(),
                close_latex: close_latex.into(),
                body: MathRow::empty(),
            },
        );
        self.cursor.path.push(PathStep {
            node_idx: idx,
            slot: SlotKind::ParensBody,
        });
        self.cursor.offset = 0;
    }

    pub fn insert_function_call(&mut self, name: &str, latex_cmd: &str) {
        self.insert_symbol(name.to_string(), format!("{latex_cmd} "), false);
        self.insert_parens("(", ")", r"\left(", r"\right)");
    }

    /// Inserts `log_{□}(□)` with cursor in the base slot (Tab jumps to argument).
    pub fn insert_log_base(&mut self) {
        self.commit_cmd_if_any();
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        let idx = off.min(row.nodes.len());
        row.nodes.insert(
            idx,
            MathNode::LogBase {
                base: MathRow::empty(),
                arg: MathRow::empty(),
            },
        );
        self.cursor.path.push(PathStep {
            node_idx: idx,
            slot: SlotKind::LogBase,
        });
        self.cursor.offset = 0;
    }

    /// Inserts `f(x)` quick template with cursor after it.
    pub fn insert_fx(&mut self) {
        self.insert_symbol("f", "f", false);
        self.insert_parens("(", ")", r"\left(", r"\right)");
        self.insert_char('x');
        self.move_right();
    }

    /// Inserts `e^{□}` with cursor inside the exponent.
    pub fn insert_e_power(&mut self) {
        self.insert_symbol("e", "e", false);
        self.insert_superscript();
    }

    /// Inserts `× 10^{□}` scientific notation with cursor inside exponent.
    pub fn insert_sci_notation(&mut self) {
        self.insert_symbol("×", r"\times ", true);
        self.insert_symbol("1", "1", false);
        self.insert_symbol("0", "0", false);
        self.insert_superscript();
    }

    /// Inserts `d/dx` or `∂/∂x` derivative operator fraction cleanly.
    pub fn insert_derivative(&mut self, partial: bool) {
        self.commit_cmd_if_any();
        let (sym_d, tex_d) = if partial {
            ("∂", r"\partial ")
        } else {
            ("d", "d")
        };
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        let idx = off.min(row.nodes.len());
        row.nodes.insert(
            idx,
            MathNode::Frac {
                num: MathRow {
                    nodes: vec![MathNode::Symbol {
                        display: sym_d.into(),
                        latex: tex_d.into(),
                        is_operator: false,
                    }],
                },
                den: MathRow {
                    nodes: vec![
                        MathNode::Symbol {
                            display: sym_d.into(),
                            latex: tex_d.into(),
                            is_operator: false,
                        },
                        MathNode::Symbol {
                            display: "x".into(),
                            latex: "x".into(),
                            is_operator: false,
                        },
                    ],
                },
            },
        );
        self.cursor.offset = idx + 1;
    }

    /// Inserts `lim_{x→□}` with cursor inside the lower limit slot right after `→`.
    pub fn insert_limit(&mut self) {
        self.commit_cmd_if_any();
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        let idx = off.min(row.nodes.len());
        let lower = MathRow {
            nodes: vec![
                MathNode::Symbol {
                    display: "x".into(),
                    latex: "x".into(),
                    is_operator: false,
                },
                MathNode::Symbol {
                    display: "→".into(),
                    latex: r"\to ".into(),
                    is_operator: true,
                },
            ],
        };
        row.nodes.insert(
            idx,
            MathNode::BigOp {
                display: "lim".into(),
                latex: r"\lim".into(),
                lower: Some(lower),
                upper: None,
            },
        );
        self.cursor.path.push(PathStep {
            node_idx: idx,
            slot: SlotKind::BigOpLower,
        });
        self.cursor.offset = 2;
    }

    pub fn insert_big_op(&mut self, display: &str, latex: &str, with_limits: bool) {
        self.commit_cmd_if_any();
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        let idx = off.min(row.nodes.len());
        row.nodes.insert(
            idx,
            MathNode::BigOp {
                display: display.to_string(),
                latex: latex.to_string(),
                lower: with_limits.then(MathRow::empty),
                upper: with_limits.then(MathRow::empty),
            },
        );
        if with_limits {
            self.cursor.path.push(PathStep {
                node_idx: idx,
                slot: SlotKind::BigOpLower,
            });
            self.cursor.offset = 0;
        } else {
            self.cursor.offset = idx + 1;
        }
    }

    pub fn insert_accent(&mut self, kind: AccentKind) {
        self.commit_cmd_if_any();
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        let idx = off.min(row.nodes.len());
        row.nodes.insert(
            idx,
            MathNode::Accent {
                kind,
                body: MathRow::empty(),
            },
        );
        self.cursor.path.push(PathStep {
            node_idx: idx,
            slot: SlotKind::AccentBody,
        });
        self.cursor.offset = 0;
    }

    /// Inserts an interactive `r × c` matrix or piecewise cases block with cursor in cell `(0, 0)`.
    pub fn insert_matrix(&mut self, kind: MatrixKind, num_rows: usize, num_cols: usize) {
        self.commit_cmd_if_any();
        let nr = num_rows.clamp(1, 6);
        let nc = num_cols.clamp(1, 6);
        let rows = (0..nr)
            .map(|_| (0..nc).map(|_| MathRow::empty()).collect())
            .collect();
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        let idx = off.min(row.nodes.len());
        row.nodes.insert(idx, MathNode::Matrix { kind, rows });
        self.cursor.path.push(PathStep {
            node_idx: idx,
            slot: SlotKind::MatrixCell(0, 0),
        });
        self.cursor.offset = 0;
    }

    pub fn matrix_add_row(&mut self) {
        let Some((depth, node_idx, cur_r, cur_c)) = self.enclosing_matrix_loc() else {
            return;
        };
        let parent_path = self.cursor.path[..depth].to_vec();
        if let Some(parent_row) = row_at_path_mut(&mut self.root, &parent_path) {
            if let Some(MathNode::Matrix { rows, .. }) = parent_row.nodes.get_mut(node_idx) {
                if rows.len() < 6 {
                    let cols = rows.first().map(|r| r.len()).unwrap_or(2).max(1);
                    let insert_at = (cur_r + 1).min(rows.len());
                    rows.insert(insert_at, (0..cols).map(|_| MathRow::empty()).collect());
                    self.cursor.path.truncate(depth);
                    self.cursor.path.push(PathStep {
                        node_idx,
                        slot: SlotKind::MatrixCell(insert_at, cur_c.min(cols - 1)),
                    });
                    self.cursor.offset = 0;
                }
            }
        }
    }

    pub fn matrix_remove_row(&mut self) {
        let Some((depth, node_idx, cur_r, cur_c)) = self.enclosing_matrix_loc() else {
            return;
        };
        let parent_path = self.cursor.path[..depth].to_vec();
        if let Some(parent_row) = row_at_path_mut(&mut self.root, &parent_path) {
            if let Some(MathNode::Matrix { rows, .. }) = parent_row.nodes.get_mut(node_idx) {
                if rows.len() > 1 && cur_r < rows.len() {
                    rows.remove(cur_r);
                    let next_r = cur_r.min(rows.len() - 1);
                    let cols = rows[next_r].len().max(1);
                    self.cursor.path.truncate(depth);
                    self.cursor.path.push(PathStep {
                        node_idx,
                        slot: SlotKind::MatrixCell(next_r, cur_c.min(cols - 1)),
                    });
                    self.cursor.offset = 0;
                }
            }
        }
    }

    pub fn matrix_add_col(&mut self) {
        let Some((depth, node_idx, cur_r, cur_c)) = self.enclosing_matrix_loc() else {
            return;
        };
        let parent_path = self.cursor.path[..depth].to_vec();
        if let Some(parent_row) = row_at_path_mut(&mut self.root, &parent_path) {
            if let Some(MathNode::Matrix { rows, .. }) = parent_row.nodes.get_mut(node_idx) {
                let cols = rows.first().map(|r| r.len()).unwrap_or(1);
                if cols < 6 {
                    let insert_at = (cur_c + 1).min(cols);
                    for r in rows.iter_mut() {
                        r.insert(insert_at, MathRow::empty());
                    }
                    self.cursor.path.truncate(depth);
                    self.cursor.path.push(PathStep {
                        node_idx,
                        slot: SlotKind::MatrixCell(cur_r.min(rows.len() - 1), insert_at),
                    });
                    self.cursor.offset = 0;
                }
            }
        }
    }

    pub fn matrix_remove_col(&mut self) {
        let Some((depth, node_idx, cur_r, cur_c)) = self.enclosing_matrix_loc() else {
            return;
        };
        let parent_path = self.cursor.path[..depth].to_vec();
        if let Some(parent_row) = row_at_path_mut(&mut self.root, &parent_path) {
            if let Some(MathNode::Matrix { rows, .. }) = parent_row.nodes.get_mut(node_idx) {
                let cols = rows.first().map(|r| r.len()).unwrap_or(1);
                if cols > 1 && cur_c < cols {
                    for r in rows.iter_mut() {
                        if cur_c < r.len() {
                            r.remove(cur_c);
                        }
                    }
                    let next_c = cur_c.min(cols - 2);
                    self.cursor.path.truncate(depth);
                    self.cursor.path.push(PathStep {
                        node_idx,
                        slot: SlotKind::MatrixCell(cur_r.min(rows.len() - 1), next_c),
                    });
                    self.cursor.offset = 0;
                }
            }
        }
    }

    /// Executes a named LaTeX command typed after `\` (e.g. `alpha`, `frac`, `sqrt`, `int`, `matrix`).
    pub fn execute_latex_command(&mut self, raw_cmd: &str) {
        let cmd = raw_cmd.trim().trim_start_matches('\\');
        match cmd {
            "frac" | "dfrac" | "tfrac" => self.insert_empty_fraction(),
            "sqrt" => self.insert_sqrt(false),
            "nthroot" | "root" => self.insert_sqrt(true),
            "int" => self.insert_big_op("∫", r"\int", false),
            "dint" => self.insert_big_op("∫", r"\int", true),
            "oint" => self.insert_big_op("∮", r"\oint", false),
            "sum" => self.insert_big_op("∑", r"\sum", true),
            "prod" => self.insert_big_op("∏", r"\prod", true),
            "lim" => self.insert_limit(),
            "vec" => self.insert_accent(AccentKind::Vec),
            "hat" => self.insert_accent(AccentKind::Hat),
            "overline" => self.insert_accent(AccentKind::Overline),
            "bmatrix" | "matrix" => self.insert_matrix(MatrixKind::Bracket, 2, 2),
            "pmatrix" => self.insert_matrix(MatrixKind::Paren, 2, 2),
            "vmatrix" | "det" => self.insert_matrix(MatrixKind::Det, 2, 2),
            "cases" => self.insert_matrix(MatrixKind::Cases, 2, 2),
            "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "arcsin" | "arccos" | "arctan"
            | "sinh" | "cosh" | "tanh" | "ln" | "log" | "exp" => {
                self.insert_symbol(cmd.to_string(), format!("\\{cmd} "), false);
            }
            _ => {
                if let Some(disp) = known_symbol_display(cmd) {
                    let is_op = matches!(
                        cmd,
                        "times"
                            | "cdot"
                            | "div"
                            | "pm"
                            | "mp"
                            | "leq"
                            | "le"
                            | "geq"
                            | "ge"
                            | "neq"
                            | "ne"
                            | "approx"
                            | "equiv"
                            | "to"
                            | "rightarrow"
                            | "leftarrow"
                            | "leftrightarrow"
                            | "Rightarrow"
                            | "Leftrightarrow"
                            | "in"
                            | "notin"
                            | "subset"
                            | "subseteq"
                            | "cup"
                            | "cap"
                            | "parallel"
                            | "perp"
                    );
                    self.insert_symbol(disp, format!("\\{cmd} "), is_op);
                } else if !cmd.is_empty() {
                    self.insert_symbol(format!("\\{cmd}"), format!("\\{cmd} "), false);
                }
            }
        }
    }

    /// Splices parsed AST nodes at the current cursor position (used for Ctrl+V paste).
    pub fn insert_row(&mut self, mut incoming: MathRow) {
        self.commit_cmd_if_any();
        if incoming.nodes.is_empty() {
            return;
        }
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        let idx = off.min(row.nodes.len());
        let count = incoming.nodes.len();
        for (i, n) in incoming.nodes.drain(..).enumerate() {
            row.nodes.insert(idx + i, n);
        }
        self.cursor.offset = idx + count;
    }

    // ── Structural Cursor Movement & Deletion ────────────────────────────────

    pub fn move_left(&mut self) {
        if let Some(ref mut buf) = self.cmd_buf {
            if buf.pop().is_none() {
                self.cmd_buf = None;
            }
            return;
        }
        let len = self.active_row().nodes.len();
        if self.cursor.offset > len {
            self.cursor.offset = len;
        }
        if self.cursor.offset > 0 {
            let target_idx = self.cursor.offset - 1;
            let enter_slot = self
                .active_row()
                .nodes
                .get(target_idx)
                .and_then(last_slot_of_node);
            if let Some(slot) = enter_slot {
                self.cursor.path.push(PathStep {
                    node_idx: target_idx,
                    slot,
                });
                self.cursor.offset = self.active_row().nodes.len();
            } else {
                self.cursor.offset = target_idx;
            }
            return;
        }

        if let Some(step) = self.cursor.path.pop() {
            let prev_slot = self
                .active_row()
                .nodes
                .get(step.node_idx)
                .and_then(|n| prev_slot_of_node(n, step.slot));
            if let Some(prev_slot) = prev_slot {
                self.cursor.path.push(PathStep {
                    node_idx: step.node_idx,
                    slot: prev_slot,
                });
                self.cursor.offset = self.active_row().nodes.len();
            } else {
                self.cursor.offset = step.node_idx.min(self.active_row().nodes.len());
            }
        }
    }

    pub fn move_right(&mut self) {
        if self.commit_cmd_if_any() {
            return;
        }
        let len = self.active_row().nodes.len();
        if self.cursor.offset < len {
            let target_idx = self.cursor.offset;
            let enter_slot = self
                .active_row()
                .nodes
                .get(target_idx)
                .and_then(first_slot_of_node);
            if let Some(slot) = enter_slot {
                self.cursor.path.push(PathStep {
                    node_idx: target_idx,
                    slot,
                });
                self.cursor.offset = 0;
            } else {
                self.cursor.offset = target_idx + 1;
            }
            return;
        }

        if let Some(step) = self.cursor.path.pop() {
            let next_slot = self
                .active_row()
                .nodes
                .get(step.node_idx)
                .and_then(|n| next_slot_of_node(n, step.slot));
            if let Some(next_slot) = next_slot {
                self.cursor.path.push(PathStep {
                    node_idx: step.node_idx,
                    slot: next_slot,
                });
                self.cursor.offset = 0;
            } else {
                self.cursor.offset = (step.node_idx + 1).min(self.active_row().nodes.len());
            }
        }
    }

    pub fn move_up(&mut self) {
        self.commit_cmd_if_any();
        let Some(last) = self.cursor.path.last().cloned() else {
            return;
        };
        let parent_path = &self.cursor.path[..self.cursor.path.len() - 1];
        let target_slot = match last.slot {
            SlotKind::FracDen => Some(SlotKind::FracNum),
            SlotKind::BigOpLower => {
                let has_upper = row_at_path(&self.root, parent_path)
                    .and_then(|r| r.nodes.get(last.node_idx))
                    .is_some_and(|n| matches!(n, MathNode::BigOp { upper: Some(_), .. }));
                has_upper.then_some(SlotKind::BigOpUpper)
            }
            SlotKind::MatrixCell(r, c) if r > 0 => Some(SlotKind::MatrixCell(r - 1, c)),
            _ => None,
        };
        if let Some(slot) = target_slot {
            if let Some(l) = self.cursor.path.last_mut() {
                l.slot = slot;
            }
            self.cursor.offset = self.active_row().nodes.len();
        }
    }

    pub fn move_down(&mut self) {
        self.commit_cmd_if_any();
        let Some(last) = self.cursor.path.last().cloned() else {
            return;
        };
        let parent_path = &self.cursor.path[..self.cursor.path.len() - 1];
        let target_slot = match last.slot {
            SlotKind::FracNum => Some(SlotKind::FracDen),
            SlotKind::BigOpUpper => {
                let has_lower = row_at_path(&self.root, parent_path)
                    .and_then(|r| r.nodes.get(last.node_idx))
                    .is_some_and(|n| matches!(n, MathNode::BigOp { lower: Some(_), .. }));
                has_lower.then_some(SlotKind::BigOpLower)
            }
            SlotKind::MatrixCell(r, c) => {
                let max_r = row_at_path(&self.root, parent_path)
                    .and_then(|row| row.nodes.get(last.node_idx))
                    .and_then(|n| match n {
                        MathNode::Matrix { rows, .. } => Some(rows.len()),
                        _ => None,
                    })
                    .unwrap_or(0);
                (r + 1 < max_r).then_some(SlotKind::MatrixCell(r + 1, c))
            }
            _ => None,
        };
        if let Some(slot) = target_slot {
            if let Some(l) = self.cursor.path.last_mut() {
                l.slot = slot;
            }
            self.cursor.offset = self.active_row().nodes.len();
        }
    }

    pub fn move_home(&mut self) {
        self.commit_cmd_if_any();
        self.cursor.offset = 0;
    }

    pub fn move_end(&mut self) {
        self.commit_cmd_if_any();
        self.cursor.offset = self.active_row().nodes.len();
    }

    pub fn tab_next(&mut self) {
        if self.commit_cmd_if_any() {
            return;
        }
        if let Some(step) = self.cursor.path.pop() {
            let next_slot = self
                .active_row()
                .nodes
                .get(step.node_idx)
                .and_then(|n| next_slot_of_node(n, step.slot));
            if let Some(next_slot) = next_slot {
                self.cursor.path.push(PathStep {
                    node_idx: step.node_idx,
                    slot: next_slot,
                });
                self.cursor.offset = self.active_row().nodes.len();
            } else {
                self.cursor.offset = (step.node_idx + 1).min(self.active_row().nodes.len());
            }
        } else {
            self.move_right();
        }
    }

    pub fn backspace(&mut self) {
        if let Some(ref mut buf) = self.cmd_buf {
            if buf.pop().is_none() {
                self.cmd_buf = None;
            }
            return;
        }

        let cur_len = self.active_row().nodes.len();
        if self.cursor.offset > cur_len {
            self.cursor.offset = cur_len;
        }

        if self.cursor.offset > 0 {
            let target_idx = self.cursor.offset - 1;
            let enter_slot = self.active_row().nodes.get(target_idx).and_then(|node| {
                if node_has_nonempty_children(node) {
                    last_slot_of_node(node)
                } else {
                    None
                }
            });
            if let Some(slot) = enter_slot {
                self.cursor.path.push(PathStep {
                    node_idx: target_idx,
                    slot,
                });
                self.cursor.offset = self.active_row().nodes.len();
                return;
            }
            let row = self.active_row_mut();
            if target_idx < row.nodes.len() {
                row.nodes.remove(target_idx);
            }
            self.cursor.offset = target_idx.min(self.active_row().nodes.len());
            return;
        }

        // At offset 0 inside a child slot:
        // Step backward on multi-slot nodes whose deletion would destroy sibling content
        // (BigOpUpper, LogArg, SqrtRadicand with index, non-(0,0) MatrixCell), while keeping
        // FracDen/SupExp/SubIdx unwrapping intact.
        if let Some(last) = self.cursor.path.last().cloned() {
            let parent_path = &self.cursor.path[..self.cursor.path.len() - 1];
            if let Some(parent_node) =
                row_at_path(&self.root, parent_path).and_then(|r| r.nodes.get(last.node_idx))
            {
                let should_step_prev = matches!(
                    last.slot,
                    SlotKind::BigOpUpper
                        | SlotKind::LogArg
                        | SlotKind::SqrtRadicand
                        | SlotKind::MatrixCell(_, _)
                ) && prev_slot_of_node(parent_node, last.slot).is_some();
                if should_step_prev {
                    self.move_left();
                    return;
                }
                // Never wipe a non-empty Matrix when backspacing at cell (0,0); step out instead.
                if matches!(parent_node, MathNode::Matrix { .. })
                    && node_has_nonempty_children(parent_node)
                {
                    self.cursor.path.pop();
                    self.cursor.offset = last.node_idx.min(self.active_row().nodes.len());
                    return;
                }
            }
        }

        let Some(step) = self.cursor.path.pop() else {
            return;
        };
        let parent_row = self.active_row_mut();
        if step.node_idx >= parent_row.nodes.len() {
            self.cursor.offset = parent_row.nodes.len();
            return;
        }
        let removed = parent_row.nodes.remove(step.node_idx);
        let unwrapped: Vec<MathNode> = match removed {
            MathNode::Frac { mut num, mut den } => {
                num.nodes.append(&mut den.nodes);
                num.nodes
            }
            MathNode::Sqrt { radicand, .. } => radicand.nodes,
            MathNode::Parens { body, .. } => body.nodes,
            MathNode::Sup { base, mut exp } => {
                let mut out = base.map(|b| b.nodes).unwrap_or_default();
                out.append(&mut exp.nodes);
                out
            }
            MathNode::Sub { base, mut sub } => {
                let mut out = base.map(|b| b.nodes).unwrap_or_default();
                out.append(&mut sub.nodes);
                out
            }
            MathNode::Accent { body, .. } => body.nodes,
            MathNode::LogBase { arg, .. } => arg.nodes,
            MathNode::Matrix { .. } | MathNode::BigOp { .. } | MathNode::Symbol { .. } => {
                Vec::new()
            }
        };
        let inserted_len = unwrapped.len();
        for (i, n) in unwrapped.into_iter().enumerate() {
            parent_row.nodes.insert(step.node_idx + i, n);
        }
        self.cursor.offset = step.node_idx + inserted_len;
    }

    pub fn delete_forward(&mut self) {
        if self.cmd_buf.take().is_some() {
            return;
        }
        let off = self.cursor.offset;
        let row = self.active_row_mut();
        if off < row.nodes.len() {
            row.nodes.remove(off);
        }
    }
}

// ── Slot Traversal Helpers ───────────────────────────────────────────────────

fn has_preceding_base(nodes: &[MathNode], idx: usize) -> bool {
    if idx == 0 {
        return false;
    }
    match &nodes[idx - 1] {
        MathNode::Symbol {
            display,
            is_operator,
            ..
        } => {
            !*is_operator
                && !display.trim().is_empty()
                && !matches!(display.as_str(), "," | ";" | ":")
        }
        MathNode::Frac { .. }
        | MathNode::Parens { .. }
        | MathNode::Sqrt { .. }
        | MathNode::Sup { .. }
        | MathNode::Sub { .. }
        | MathNode::Accent { .. }
        | MathNode::Matrix { .. } => true,
        _ => false,
    }
}

fn first_slot_of_node(node: &MathNode) -> Option<SlotKind> {
    match node {
        MathNode::Symbol { .. } => None,
        MathNode::Frac { .. } => Some(SlotKind::FracNum),
        MathNode::Sup { base, .. } => Some(if base.is_some() {
            SlotKind::SupBase
        } else {
            SlotKind::SupExp
        }),
        MathNode::Sub { base, .. } => Some(if base.is_some() {
            SlotKind::SubBase
        } else {
            SlotKind::SubIdx
        }),
        MathNode::Sqrt { index, .. } => Some(if index.is_some() {
            SlotKind::SqrtIndex
        } else {
            SlotKind::SqrtRadicand
        }),
        MathNode::Parens { .. } => Some(SlotKind::ParensBody),
        MathNode::BigOp { lower, upper, .. } => {
            if lower.is_some() {
                Some(SlotKind::BigOpLower)
            } else if upper.is_some() {
                Some(SlotKind::BigOpUpper)
            } else {
                None
            }
        }
        MathNode::LogBase { .. } => Some(SlotKind::LogBase),
        MathNode::Matrix { rows, .. } => (!rows.is_empty() && !rows[0].is_empty())
            .then_some(SlotKind::MatrixCell(0, 0)),
        MathNode::Accent { .. } => Some(SlotKind::AccentBody),
    }
}

fn last_slot_of_node(node: &MathNode) -> Option<SlotKind> {
    match node {
        MathNode::Symbol { .. } => None,
        MathNode::Frac { .. } => Some(SlotKind::FracDen),
        MathNode::Sup { .. } => Some(SlotKind::SupExp),
        MathNode::Sub { .. } => Some(SlotKind::SubIdx),
        MathNode::Sqrt { .. } => Some(SlotKind::SqrtRadicand),
        MathNode::Parens { .. } => Some(SlotKind::ParensBody),
        MathNode::BigOp { lower, upper, .. } => {
            if upper.is_some() {
                Some(SlotKind::BigOpUpper)
            } else if lower.is_some() {
                Some(SlotKind::BigOpLower)
            } else {
                None
            }
        }
        MathNode::LogBase { .. } => Some(SlotKind::LogArg),
        MathNode::Matrix { rows, .. } => {
            let r = rows.len().checked_sub(1)?;
            let c = rows[r].len().checked_sub(1)?;
            Some(SlotKind::MatrixCell(r, c))
        }
        MathNode::Accent { .. } => Some(SlotKind::AccentBody),
    }
}

fn next_slot_of_node(node: &MathNode, cur: SlotKind) -> Option<SlotKind> {
    match (node, cur) {
        (MathNode::Frac { .. }, SlotKind::FracNum) => Some(SlotKind::FracDen),
        (MathNode::Sup { .. }, SlotKind::SupBase) => Some(SlotKind::SupExp),
        (MathNode::Sub { .. }, SlotKind::SubBase) => Some(SlotKind::SubIdx),
        (MathNode::Sqrt { .. }, SlotKind::SqrtIndex) => Some(SlotKind::SqrtRadicand),
        (MathNode::BigOp { upper: Some(_), .. }, SlotKind::BigOpLower) => {
            Some(SlotKind::BigOpUpper)
        }
        (MathNode::LogBase { .. }, SlotKind::LogBase) => Some(SlotKind::LogArg),
        (MathNode::Matrix { rows, .. }, SlotKind::MatrixCell(r, c)) => {
            if c + 1 < rows.get(r).map(|row| row.len()).unwrap_or(0) {
                Some(SlotKind::MatrixCell(r, c + 1))
            } else if r + 1 < rows.len() && !rows[r + 1].is_empty() {
                Some(SlotKind::MatrixCell(r + 1, 0))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn prev_slot_of_node(node: &MathNode, cur: SlotKind) -> Option<SlotKind> {
    match (node, cur) {
        (MathNode::Frac { .. }, SlotKind::FracDen) => Some(SlotKind::FracNum),
        (MathNode::Sup { base: Some(_), .. }, SlotKind::SupExp) => Some(SlotKind::SupBase),
        (MathNode::Sub { base: Some(_), .. }, SlotKind::SubIdx) => Some(SlotKind::SubBase),
        (MathNode::Sqrt { index: Some(_), .. }, SlotKind::SqrtRadicand) => {
            Some(SlotKind::SqrtIndex)
        }
        (MathNode::BigOp { lower: Some(_), .. }, SlotKind::BigOpUpper) => {
            Some(SlotKind::BigOpLower)
        }
        (MathNode::LogBase { .. }, SlotKind::LogArg) => Some(SlotKind::LogBase),
        (MathNode::Matrix { rows, .. }, SlotKind::MatrixCell(r, c)) => {
            if c > 0 {
                Some(SlotKind::MatrixCell(r, c - 1))
            } else if r > 0 {
                let prev_cols = rows[r - 1].len().checked_sub(1)?;
                Some(SlotKind::MatrixCell(r - 1, prev_cols))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn node_has_nonempty_children(node: &MathNode) -> bool {
    match node {
        MathNode::Symbol { .. } => false,
        MathNode::Frac { num, den } => !num.is_empty() || !den.is_empty(),
        MathNode::Sup { base, exp } => {
            base.as_ref().is_some_and(|b| !b.is_empty()) || !exp.is_empty()
        }
        MathNode::Sub { base, sub } => {
            base.as_ref().is_some_and(|b| !b.is_empty()) || !sub.is_empty()
        }
        MathNode::Sqrt { index, radicand } => {
            index.as_ref().is_some_and(|r| !r.is_empty()) || !radicand.is_empty()
        }
        MathNode::Parens { body, .. } => !body.is_empty(),
        MathNode::BigOp { lower, upper, .. } => {
            lower.as_ref().is_some_and(|r| !r.is_empty())
                || upper.as_ref().is_some_and(|r| !r.is_empty())
        }
        MathNode::LogBase { base, arg } => !base.is_empty() || !arg.is_empty(),
        MathNode::Matrix { rows, .. } => rows.iter().any(|r| r.iter().any(|c| !c.is_empty())),
        MathNode::Accent { body, .. } => !body.is_empty(),
    }
}

fn slot_ref(node: &MathNode, slot: SlotKind) -> Option<&MathRow> {
    match (node, slot) {
        (MathNode::Frac { num, .. }, SlotKind::FracNum) => Some(num),
        (MathNode::Frac { den, .. }, SlotKind::FracDen) => Some(den),
        (MathNode::Sup { base: Some(b), .. }, SlotKind::SupBase) => Some(b),
        (MathNode::Sup { exp, .. }, SlotKind::SupExp) => Some(exp),
        (MathNode::Sub { base: Some(b), .. }, SlotKind::SubBase) => Some(b),
        (MathNode::Sub { sub, .. }, SlotKind::SubIdx) => Some(sub),
        (MathNode::Sqrt { index: Some(i), .. }, SlotKind::SqrtIndex) => Some(i),
        (MathNode::Sqrt { radicand, .. }, SlotKind::SqrtRadicand) => Some(radicand),
        (MathNode::Parens { body, .. }, SlotKind::ParensBody) => Some(body),
        (MathNode::BigOp { lower: Some(l), .. }, SlotKind::BigOpLower) => Some(l),
        (MathNode::BigOp { upper: Some(u), .. }, SlotKind::BigOpUpper) => Some(u),
        (MathNode::LogBase { base, .. }, SlotKind::LogBase) => Some(base),
        (MathNode::LogBase { arg, .. }, SlotKind::LogArg) => Some(arg),
        (MathNode::Matrix { rows, .. }, SlotKind::MatrixCell(r, c)) => {
            rows.get(r).and_then(|row| row.get(c))
        }
        (MathNode::Accent { body, .. }, SlotKind::AccentBody) => Some(body),
        _ => None,
    }
}

fn slot_mut(node: &mut MathNode, slot: SlotKind) -> Option<&mut MathRow> {
    match (node, slot) {
        (MathNode::Frac { num, .. }, SlotKind::FracNum) => Some(num),
        (MathNode::Frac { den, .. }, SlotKind::FracDen) => Some(den),
        (MathNode::Sup { base: Some(b), .. }, SlotKind::SupBase) => Some(b),
        (MathNode::Sup { exp, .. }, SlotKind::SupExp) => Some(exp),
        (MathNode::Sub { base: Some(b), .. }, SlotKind::SubBase) => Some(b),
        (MathNode::Sub { sub, .. }, SlotKind::SubIdx) => Some(sub),
        (MathNode::Sqrt { index: Some(i), .. }, SlotKind::SqrtIndex) => Some(i),
        (MathNode::Sqrt { radicand, .. }, SlotKind::SqrtRadicand) => Some(radicand),
        (MathNode::Parens { body, .. }, SlotKind::ParensBody) => Some(body),
        (MathNode::BigOp { lower: Some(l), .. }, SlotKind::BigOpLower) => Some(l),
        (MathNode::BigOp { upper: Some(u), .. }, SlotKind::BigOpUpper) => Some(u),
        (MathNode::LogBase { base, .. }, SlotKind::LogBase) => Some(base),
        (MathNode::LogBase { arg, .. }, SlotKind::LogArg) => Some(arg),
        (MathNode::Matrix { rows, .. }, SlotKind::MatrixCell(r, c)) => {
            rows.get_mut(r).and_then(|row| row.get_mut(c))
        }
        (MathNode::Accent { body, .. }, SlotKind::AccentBody) => Some(body),
        _ => None,
    }
}

fn row_at_path<'a>(root: &'a MathRow, path: &[PathStep]) -> Option<&'a MathRow> {
    let mut cur = root;
    for step in path {
        let node = cur.nodes.get(step.node_idx)?;
        cur = slot_ref(node, step.slot)?;
    }
    Some(cur)
}

fn row_at_path_mut<'a>(root: &'a mut MathRow, path: &[PathStep]) -> Option<&'a mut MathRow> {
    let mut cur = root;
    for step in path {
        let node = cur.nodes.get_mut(step.node_idx)?;
        cur = slot_mut(node, step.slot)?;
    }
    Some(cur)
}

// ── LaTeX Serializer ─────────────────────────────────────────────────────────

pub fn serialize_row_to_latex(row: &MathRow) -> String {
    let mut out = String::new();
    for node in &row.nodes {
        match node {
            MathNode::Symbol { latex, .. } => {
                if out.ends_with(|c: char| c.is_ascii_alphabetic())
                    && out.rfind('\\').is_some_and(|bs| {
                        out[bs + 1..].chars().all(|c| c.is_ascii_alphabetic())
                            && !out[bs + 1..].is_empty()
                    })
                    && latex.starts_with(|c: char| c.is_ascii_alphabetic())
                {
                    out.push(' ');
                }
                out.push_str(latex);
            }
            MathNode::Frac { num, den } => {
                let n = serialize_row_to_latex(num);
                let d = serialize_row_to_latex(den);
                out.push_str(&format!("\\frac{{{n}}}{{{d}}}"));
            }
            MathNode::Sup { base, exp } => {
                if let Some(b) = base {
                    let bs = serialize_row_to_latex(b);
                    if b.nodes.len() > 1 {
                        out.push_str(&format!("{{{bs}}}"));
                    } else {
                        out.push_str(&bs);
                    }
                }
                let e = serialize_row_to_latex(exp);
                if !e.is_empty() {
                    out.push_str(&format!("^{{{e}}}"));
                }
            }
            MathNode::Sub { base, sub } => {
                if let Some(b) = base {
                    let bs = serialize_row_to_latex(b);
                    if b.nodes.len() > 1 {
                        out.push_str(&format!("{{{bs}}}"));
                    } else {
                        out.push_str(&bs);
                    }
                }
                let s = serialize_row_to_latex(sub);
                if !s.is_empty() {
                    out.push_str(&format!("_{{{s}}}"));
                }
            }
            MathNode::Sqrt { index, radicand } => {
                let r = serialize_row_to_latex(radicand);
                if let Some(idx) = index {
                    let i = serialize_row_to_latex(idx);
                    if i.is_empty() {
                        out.push_str(&format!("\\sqrt{{{r}}}"));
                    } else {
                        out.push_str(&format!("\\sqrt[{i}]{{{r}}}"));
                    }
                } else {
                    out.push_str(&format!("\\sqrt{{{r}}}"));
                }
            }
            MathNode::Parens {
                open_latex,
                close_latex,
                body,
                ..
            } => {
                let b = serialize_row_to_latex(body);
                out.push_str(open_latex);
                out.push_str(&b);
                out.push_str(close_latex);
            }
            MathNode::BigOp {
                latex,
                lower,
                upper,
                ..
            } => {
                out.push_str(latex);
                if let Some(l) = lower {
                    let ls = serialize_row_to_latex(l);
                    if !ls.is_empty() {
                        out.push_str(&format!("_{{{ls}}}"));
                    }
                }
                if let Some(u) = upper {
                    let us = serialize_row_to_latex(u);
                    if !us.is_empty() {
                        out.push_str(&format!("^{{{us}}}"));
                    }
                }
                out.push(' ');
            }
            MathNode::LogBase { base, arg } => {
                let b = serialize_row_to_latex(base);
                let a = serialize_row_to_latex(arg);
                if b.is_empty() {
                    out.push_str(&format!("\\log\\left({a}\\right)"));
                } else {
                    out.push_str(&format!("\\log_{{{b}}}\\left({a}\\right)"));
                }
            }
            MathNode::Matrix { kind, rows } => {
                let env = kind.env_name();
                let body = rows
                    .iter()
                    .map(|r| {
                        r.iter()
                            .map(serialize_row_to_latex)
                            .collect::<Vec<_>>()
                            .join(" & ")
                    })
                    .collect::<Vec<_>>()
                    .join(r" \\ ");
                out.push_str(&format!("\\begin{{{env}}} {body} \\end{{{env}}}"));
            }
            MathNode::Accent { kind, body } => {
                let b = serialize_row_to_latex(body);
                out.push_str(&format!("{}{{{b}}}", kind.latex_cmd()));
            }
        }
    }
    out.trim().to_string()
}

// ── LaTeX -> MathRow Parser (Lossless Round-Trip for Edit Decks) ─────────────

const MAX_MATH_PARSE_DEPTH: usize = 64;
const MAX_MATH_INPUT_CHARS: usize = 32_768;

pub fn parse_latex_to_row(raw: &str) -> MathRow {
    let normalized = normalize_latex(raw);
    let chars: Vec<char> = normalized.chars().take(MAX_MATH_INPUT_CHARS).collect();
    let mut pos = 0usize;
    parse_row_until_depth(&chars, &mut pos, None, 0)
}

fn parse_row_until(chars: &[char], pos: &mut usize, stop_char: Option<char>) -> MathRow {
    parse_row_until_depth(chars, pos, stop_char, 0)
}

fn parse_row_until_depth(
    chars: &[char],
    pos: &mut usize,
    stop_char: Option<char>,
    depth: usize,
) -> MathRow {
    if depth >= MAX_MATH_PARSE_DEPTH {
        while *pos < chars.len() {
            if Some(chars[*pos]) == stop_char {
                *pos += 1;
                break;
            }
            *pos += 1;
        }
        return MathRow::empty();
    }
    let mut nodes = Vec::new();
    while *pos < chars.len() {
        let ch = chars[*pos];
        if Some(ch) == stop_char {
            *pos += 1;
            break;
        }
        if ch == '\\' && peek_command(chars, *pos).as_deref() == Some("right") {
            break;
        }
        match ch {
            '{' => {
                *pos += 1;
                let mut inner = parse_row_until_depth(chars, pos, Some('}'), depth + 1);
                nodes.append(&mut inner.nodes);
            }
            '}' => {
                *pos += 1;
                break;
            }
            '^' => {
                *pos += 1;
                let exp = parse_arg_row_depth(chars, pos, depth + 1);
                nodes.push(MathNode::Sup { base: None, exp });
            }
            '_' => {
                *pos += 1;
                let sub = parse_arg_row_depth(chars, pos, depth + 1);
                nodes.push(MathNode::Sub { base: None, sub });
            }
            '\\' => {
                *pos += 1;
                if *pos >= chars.len() {
                    break;
                }
                let next = chars[*pos];
                if !next.is_ascii_alphabetic() {
                    *pos += 1;
                    match next {
                        ' ' | ',' | ';' | ':' => {
                            nodes.push(MathNode::Symbol {
                                display: " ".into(),
                                latex: r"\ ".into(),
                                is_operator: false,
                            });
                        }
                        '{' | '}' | '|' => {
                            nodes.push(MathNode::Symbol {
                                display: next.to_string(),
                                latex: format!("\\{next}"),
                                is_operator: false,
                            });
                        }
                        _ => {}
                    }
                    continue;
                }
                let start = *pos;
                while *pos < chars.len() && chars[*pos].is_ascii_alphabetic() {
                    *pos += 1;
                }
                let cmd: String = chars[start..*pos].iter().collect();
                match cmd.as_str() {
                    "begin" => {
                        let env_name = parse_braced_string(chars, pos);
                        if let Some(mat) = parse_matrix_environment(&env_name, chars, pos) {
                            nodes.push(mat);
                        }
                    }
                    "frac" | "dfrac" | "tfrac" => {
                        let num = parse_arg_row(chars, pos);
                        let den = parse_arg_row(chars, pos);
                        nodes.push(MathNode::Frac { num, den });
                    }
                    "sqrt" => {
                        skip_ws(chars, pos);
                        let index = if *pos < chars.len() && chars[*pos] == '[' {
                            *pos += 1;
                            Some(parse_row_until(chars, pos, Some(']')))
                        } else {
                            None
                        };
                        let radicand = parse_arg_row(chars, pos);
                        nodes.push(MathNode::Sqrt { index, radicand });
                    }
                    "vec" => {
                        let body = parse_arg_row(chars, pos);
                        nodes.push(MathNode::Accent {
                            kind: AccentKind::Vec,
                            body,
                        });
                    }
                    "hat" => {
                        let body = parse_arg_row(chars, pos);
                        nodes.push(MathNode::Accent {
                            kind: AccentKind::Hat,
                            body,
                        });
                    }
                    "overline" => {
                        let body = parse_arg_row(chars, pos);
                        nodes.push(MathNode::Accent {
                            kind: AccentKind::Overline,
                            body,
                        });
                    }
                    "log" => {
                        let saved = *pos;
                        skip_ws(chars, pos);
                        if *pos < chars.len() && chars[*pos] == '_' {
                            *pos += 1;
                            let base = parse_arg_row(chars, pos);
                            skip_ws(chars, pos);
                            let arg = if *pos < chars.len()
                                && chars[*pos] == '\\'
                                && peek_command(chars, *pos).as_deref() == Some("left")
                            {
                                *pos += 5;
                                skip_ws(chars, pos);
                                let _ = parse_delim(chars, pos);
                                let inner = parse_row_until(chars, pos, None);
                                if *pos < chars.len()
                                    && chars[*pos] == '\\'
                                    && peek_command(chars, *pos).as_deref() == Some("right")
                                {
                                    *pos += 6;
                                    skip_ws(chars, pos);
                                    let _ = parse_delim(chars, pos);
                                }
                                inner
                            } else if *pos < chars.len() && chars[*pos] == '(' {
                                *pos += 1;
                                parse_row_until(chars, pos, Some(')'))
                            } else {
                                parse_arg_row(chars, pos)
                            };
                            nodes.push(MathNode::LogBase { base, arg });
                        } else {
                            *pos = saved;
                            nodes.push(MathNode::Symbol {
                                display: "log".into(),
                                latex: r"\log ".into(),
                                is_operator: false,
                            });
                        }
                    }
                    "left" => {
                        skip_ws(chars, pos);
                        let (open_disp, open_tex, close_disp, close_tex) = parse_delim(chars, pos);
                        let body = parse_row_until(chars, pos, None);
                        if *pos < chars.len()
                            && chars[*pos] == '\\'
                            && peek_command(chars, *pos).as_deref() == Some("right")
                        {
                            *pos += 6;
                            skip_ws(chars, pos);
                            let _ = parse_delim(chars, pos);
                        }
                        nodes.push(MathNode::Parens {
                            open: open_disp,
                            close: close_disp,
                            open_latex: format!("\\left{open_tex}"),
                            close_latex: format!("\\right{close_tex}"),
                            body,
                        });
                    }
                    "int" | "oint" | "sum" | "prod" | "lim" => {
                        let disp = match cmd.as_str() {
                            "int" => "∫",
                            "oint" => "∮",
                            "sum" => "∑",
                            "prod" => "∏",
                            _ => "lim",
                        };
                        let mut lower = None;
                        let mut upper = None;
                        loop {
                            let saved = *pos;
                            skip_ws(chars, pos);
                            if *pos < chars.len() && chars[*pos] == '_' {
                                *pos += 1;
                                lower = Some(parse_arg_row(chars, pos));
                            } else if *pos < chars.len() && chars[*pos] == '^' {
                                *pos += 1;
                                upper = Some(parse_arg_row(chars, pos));
                            } else {
                                *pos = saved;
                                break;
                            }
                        }
                        nodes.push(MathNode::BigOp {
                            display: disp.to_string(),
                            latex: format!("\\{cmd}"),
                            lower,
                            upper,
                        });
                    }
                    "text" | "mathrm" | "mathbf" | "mathit" | "operatorname" => {
                        let mut inner = parse_arg_row(chars, pos);
                        nodes.append(&mut inner.nodes);
                    }
                    "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "arcsin" | "arccos"
                    | "arctan" | "sinh" | "cosh" | "tanh" | "ln" | "exp" => {
                        nodes.push(MathNode::Symbol {
                            display: cmd.clone(),
                            latex: format!("\\{cmd} "),
                            is_operator: false,
                        });
                    }
                    _ => {
                        let disp = known_symbol_display(&cmd)
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("\\{cmd}"));
                        let is_op = matches!(
                            cmd.as_str(),
                            "times"
                                | "cdot"
                                | "div"
                                | "pm"
                                | "mp"
                                | "leq"
                                | "le"
                                | "geq"
                                | "ge"
                                | "neq"
                                | "ne"
                                | "approx"
                                | "equiv"
                                | "to"
                                | "rightarrow"
                                | "leftarrow"
                                | "leftrightarrow"
                                | "Rightarrow"
                                | "Leftrightarrow"
                        );
                        nodes.push(MathNode::Symbol {
                            display: disp,
                            latex: format!("\\{cmd} "),
                            is_operator: is_op,
                        });
                    }
                }
            }
            ' ' | '\t' | '\n' => {
                *pos += 1;
            }
            _ => {
                *pos += 1;
                let (disp, tex, is_op) = match ch {
                    '-' => ("−".to_string(), "-".to_string(), true),
                    '+' | '=' | '<' | '>' => (ch.to_string(), ch.to_string(), true),
                    _ => (ch.to_string(), ch.to_string(), false),
                };
                nodes.push(MathNode::Symbol {
                    display: disp,
                    latex: tex,
                    is_operator: is_op,
                });
            }
        }
    }
    MathRow { nodes }
}

fn parse_braced_string(chars: &[char], pos: &mut usize) -> String {
    skip_ws(chars, pos);
    if *pos < chars.len() && chars[*pos] == '{' {
        *pos += 1;
        let start = *pos;
        while *pos < chars.len() && chars[*pos] != '}' {
            *pos += 1;
        }
        let s: String = chars[start..*pos].iter().collect();
        if *pos < chars.len() && chars[*pos] == '}' {
            *pos += 1;
        }
        return s.trim().to_string();
    }
    String::new()
}

fn parse_matrix_environment(env: &str, chars: &[char], pos: &mut usize) -> Option<MathNode> {
    let kind = match env {
        "bmatrix" | "Bmatrix" | "matrix" => MatrixKind::Bracket,
        "pmatrix" => MatrixKind::Paren,
        "vmatrix" | "Vmatrix" => MatrixKind::Det,
        "cases" => MatrixKind::Cases,
        _ => return None,
    };

    // Capture raw body until matching `\end{env}` (respecting nested `\begin`..`\end`)
    let start = *pos;
    let mut depth = 1usize;
    let mut body_end = chars.len();
    while *pos < chars.len() {
        if chars[*pos] == '\\' {
            if let Some(c) = peek_command(chars, *pos) {
                if c == "begin" {
                    depth += 1;
                } else if c == "end" {
                    depth -= 1;
                    if depth == 0 {
                        body_end = *pos;
                        *pos += 4; // `\end`
                        let _ = parse_braced_string(chars, pos);
                        break;
                    }
                }
            }
        }
        *pos += 1;
    }

    let body_str: String = chars[start..body_end].iter().collect();
    let mut rows: Vec<Vec<MathRow>> = Vec::new();
    for raw_row in split_top_level(&body_str, r"\\") {
        let mut cells: Vec<MathRow> = Vec::new();
        for raw_cell in split_top_level(&raw_row, "&") {
            cells.push(parse_latex_to_row(raw_cell.trim()));
        }
        if !cells.is_empty() {
            rows.push(cells);
        }
    }
    if rows.is_empty() {
        rows.push(vec![MathRow::empty()]);
    }
    // Normalize rectangular column count
    let max_cols = rows.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
    for r in &mut rows {
        while r.len() < max_cols {
            r.push(MathRow::empty());
        }
    }
    Some(MathNode::Matrix { kind, rows })
}

fn split_top_level(input: &str, sep: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let sep_b = sep.as_bytes();
    let mut brace_depth = 0usize;
    let mut env_depth = 0usize;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            brace_depth += 1;
            i += 1;
            continue;
        }
        if bytes[i] == b'}' {
            brace_depth = brace_depth.saturating_sub(1);
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"\\begin{") {
            env_depth += 1;
            i += 7;
            continue;
        }
        if bytes[i..].starts_with(b"\\end{") {
            env_depth = env_depth.saturating_sub(1);
            i += 5;
            continue;
        }
        if brace_depth == 0 && env_depth == 0 && bytes[i..].starts_with(sep_b) {
            out.push(input[start..i].to_string());
            i += sep_b.len();
            start = i;
            continue;
        }
        i += 1;
    }
    out.push(input[start..].to_string());
    out
}

fn parse_arg_row(chars: &[char], pos: &mut usize) -> MathRow {
    parse_arg_row_depth(chars, pos, 1)
}

fn parse_arg_row_depth(chars: &[char], pos: &mut usize, depth: usize) -> MathRow {
    skip_ws(chars, pos);
    if *pos >= chars.len() || depth >= MAX_MATH_PARSE_DEPTH {
        return MathRow::empty();
    }
    if chars[*pos] == '{' {
        *pos += 1;
        return parse_row_until_depth(chars, pos, Some('}'), depth + 1);
    }
    if chars[*pos] == '\\' {
        let start = *pos;
        *pos += 1;
        while *pos < chars.len() && chars[*pos].is_ascii_alphabetic() {
            *pos += 1;
        }
        let slice: String = chars[start..*pos].iter().collect();
        return parse_latex_to_row(&slice);
    }
    let ch = chars[*pos];
    *pos += 1;
    MathRow {
        nodes: vec![MathNode::Symbol {
            display: ch.to_string(),
            latex: ch.to_string(),
            is_operator: false,
        }],
    }
}

fn parse_delim(chars: &[char], pos: &mut usize) -> (String, String, String, String) {
    if *pos >= chars.len() {
        return ("(".into(), "(".into(), ")".into(), ")".into());
    }
    let ch = chars[*pos];
    *pos += 1;
    match ch {
        '(' => ("(".into(), "(".into(), ")".into(), ")".into()),
        '[' => ("[".into(), "[".into(), "]".into(), "]".into()),
        '|' => ("|".into(), "|".into(), "|".into(), "|".into()),
        '\\' if *pos < chars.len() => {
            let next = chars[*pos];
            *pos += 1;
            if next == '{' {
                ("{".into(), r"\{".into(), "}".into(), r"\}".into())
            } else {
                ("|".into(), r"\|".into(), "|".into(), r"\|".into())
            }
        }
        _ => ("(".into(), "(".into(), ")".into(), ")".into()),
    }
}

fn peek_command(chars: &[char], pos: usize) -> Option<String> {
    if pos >= chars.len() || chars[pos] != '\\' {
        return None;
    }
    let mut i = pos + 1;
    let start = i;
    while i < chars.len() && chars[i].is_ascii_alphabetic() {
        i += 1;
    }
    (i > start).then(|| chars[start..i].iter().collect())
}

fn skip_ws(chars: &[char], pos: &mut usize) {
    while *pos < chars.len() && chars[*pos].is_whitespace() {
        *pos += 1;
    }
}

pub fn known_symbol_display(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" | "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" | "vartheta" => "θ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" => "π",
        "rho" => "ρ",
        "sigma" => "σ",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" | "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "infty" => "∞",
        "partial" => "∂",
        "nabla" => "∇",
        "pm" => "±",
        "mp" => "∓",
        "times" => "×",
        "cdot" => "·",
        "div" => "÷",
        "leq" | "le" => "≤",
        "geq" | "ge" => "≥",
        "neq" | "ne" => "≠",
        "approx" => "≈",
        "equiv" => "≡",
        "to" | "rightarrow" | "rarr" => "→",
        "leftarrow" | "larr" => "←",
        "leftrightarrow" | "lrarr" => "↔",
        "Rightarrow" => "⇒",
        "Leftrightarrow" => "⇔",
        "forall" => "∀",
        "exists" => "∃",
        "in" => "∈",
        "notin" => "∉",
        "subset" => "⊂",
        "subseteq" => "⊆",
        "cup" => "∪",
        "cap" => "∩",
        "angle" => "∠",
        "circ" | "degree" => "°",
        "parallel" => "∥",
        "perp" => "⊥",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slash_shortcut_lifts_preceding_term_into_fraction_and_navigates() {
        let mut doc = MathEditorDoc::new();
        doc.insert_char('8');
        doc.insert_char('5');
        doc.insert_char('/');
        doc.insert_char('2');
        doc.insert_char('3');
        doc.insert_char('1');
        doc.move_right();
        doc.insert_char('+');
        doc.insert_char('x');
        doc.insert_char('^');
        doc.insert_char('2');
        assert_eq!(doc.to_latex(), r"\frac{85}{231}+x^{2}");
    }

    #[test]
    fn nested_nth_root_and_latex_commands_work() {
        let mut doc = MathEditorDoc::new();
        doc.insert_sqrt(true);
        doc.insert_char('4');
        doc.tab_next();
        doc.insert_sqrt(false);
        doc.insert_char('\\');
        for c in "alpha".chars() {
            doc.insert_char(c);
        }
        doc.insert_char(' ');
        assert_eq!(doc.to_latex(), r"\sqrt[4]{\sqrt{\alpha}}");
    }

    #[test]
    fn matrix_navigation_resizing_and_roundtrip_work() {
        let mut doc = MathEditorDoc::new();
        doc.insert_matrix(MatrixKind::Bracket, 2, 2);
        assert!(doc.cursor_in_matrix());
        doc.insert_char('1');
        doc.tab_next();
        doc.insert_char('2');
        doc.tab_next();
        doc.insert_char('3');
        doc.tab_next();
        doc.insert_char('4');
        assert_eq!(doc.to_latex(), r"\begin{bmatrix} 1 & 2 \\ 3 & 4 \end{bmatrix}");

        // Dynamic +Row appends a 3rd row
        doc.matrix_add_row();
        doc.insert_char('5');
        assert_eq!(
            doc.to_latex(),
            r"\begin{bmatrix} 1 & 2 \\ 3 & 4 \\  & 5 \end{bmatrix}"
        );

        // Round-trip parse back into AST
        let reparsed = MathEditorDoc::from_latex(r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}");
        assert_eq!(
            reparsed.to_latex(),
            r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}"
        );
    }

    #[test]
    fn definite_vs_indefinite_integral_and_log_base_work() {
        let mut indef = MathEditorDoc::new();
        indef.insert_big_op("∫", r"\int", false);
        indef.insert_char('x');
        assert_eq!(indef.to_latex(), r"\int x");

        let mut def = MathEditorDoc::new();
        def.insert_big_op("∫", r"\int", true);
        def.insert_char('0');
        def.tab_next();
        def.insert_char('1');
        def.tab_next();
        def.insert_char('x');
        assert_eq!(def.to_latex(), r"\int_{0}^{1} x");

        let mut lg = MathEditorDoc::new();
        lg.insert_log_base();
        lg.insert_char('2');
        lg.tab_next();
        lg.insert_char('8');
        assert_eq!(lg.to_latex(), r"\log_{2}\left(8\right)");
        let parsed_lg = MathEditorDoc::from_latex(&lg.to_latex());
        assert_eq!(parsed_lg.to_latex(), r"\log_{2}\left(8\right)");
    }

    #[test]
    fn two_char_shortcuts_and_roundtrip_parse_work() {
        let mut doc = MathEditorDoc::new();
        doc.insert_char('a');
        doc.insert_char('<');
        doc.insert_char('=');
        doc.insert_char('b');
        assert_eq!(doc.to_latex(), r"a\leq b");

        let parsed = MathEditorDoc::from_latex(r"\frac{R_{1}R_{2}}{R_{1}+R_{2}}");
        assert_eq!(parsed.to_latex(), r"\frac{R_{1}R_{2}}{R_{1}+R_{2}}");
    }

    #[test]
    fn backspace_unwraps_fraction_cleanly() {
        let mut doc = MathEditorDoc::new();
        doc.insert_char('a');
        doc.insert_char('/');
        doc.backspace();
        assert_eq!(doc.to_latex(), "a");
        assert!(doc.cursor.path.is_empty());
    }

    #[test]
    fn smart_sup_and_sub_create_base_when_empty_or_attach_to_term() {
        // Empty canvas -> Sup creates base + exp slots, cursor starts in base
        let mut doc = MathEditorDoc::new();
        doc.insert_superscript();
        doc.insert_char('2');
        doc.move_right();
        doc.insert_char('n');
        assert_eq!(doc.to_latex(), "2^{n}");

        // After operator '+' -> Sub creates base + sub slots
        doc.move_right();
        doc.insert_char('+');
        doc.insert_subscript();
        doc.insert_char('R');
        doc.tab_next();
        doc.insert_char('1');
        assert_eq!(doc.to_latex(), "2^{n}+R_{1}");

        // After a term 'x' -> Sup attaches directly to 'x'
        let mut attached = MathEditorDoc::new();
        attached.insert_char('x');
        attached.insert_superscript();
        attached.insert_char('3');
        assert_eq!(attached.to_latex(), "x^{3}");
    }

    #[test]
    fn v102_regression_unicode_matrix_limit_cursor_and_depth_cap() {
        // 1. Multi-byte UTF-8 inside matrix must never panic split_top_level
        let mat = MathEditorDoc::from_latex(r"\begin{bmatrix} α & β \\ −1 & π \end{bmatrix}");
        assert!(!mat.is_empty());

        // 2. move_up() inside \lim (upper == None) must not corrupt cursor path
        let mut lim_doc = MathEditorDoc::new();
        lim_doc.insert_limit();
        lim_doc.insert_char('z');
        lim_doc.move_up();
        lim_doc.backspace();
        // Backspace removed 'z' cleanly without getting stuck or corrupting path
        assert!(!lim_doc.to_latex().contains('z'));

        // 3. Backspace at (0,0) of a non-empty matrix must not destroy cells
        let mut mdoc = MathEditorDoc::new();
        mdoc.insert_matrix(MatrixKind::Bracket, 2, 2);
        mdoc.insert_char('7');
        mdoc.move_home();
        mdoc.backspace();
        assert!(mdoc.to_latex().contains('7'));

        // 4. Deeply nested braces must not stack overflow
        let deep = format!("{}{}", "{".repeat(500), "}".repeat(500));
        let _ = MathEditorDoc::from_latex(&deep);
    }
}
