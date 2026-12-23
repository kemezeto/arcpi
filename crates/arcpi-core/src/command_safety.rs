//! Shell 命令安全判定（保守策略：凡无法确定解析、含展开/通配/重定向或高危破坏性操作一律标为不安全）。
//!
//! 仅用于风险提示与未来「记住规则」白名单过滤；不得替代用户显式审批（遵守 C4）。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellFlavor {
    Posix,
    PowerShell,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSafetyVerdict {
    pub is_safe: bool,
    pub reason: Option<String>,
    pub unsafe_steps: Vec<String>,
}

impl CommandSafetyVerdict {
    fn safe() -> Self {
        Self {
            is_safe: true,
            reason: None,
            unsafe_steps: Vec::new(),
        }
    }

    fn unsafe_with(reason: impl Into<String>, unsafe_steps: Vec<String>) -> Self {
        Self {
            is_safe: false,
            reason: Some(reason.into()),
            unsafe_steps,
        }
    }
}

fn is_syntax_meta(c: char) -> bool {
    matches!(
        c,
        '$' | '`' | '(' | ')' | '{' | '}' | '<' | '>' | '!' | '*' | '?' | '[' | ']'
    )
}

/// 将命令行按 `&&`、`||`、`;`、`|` 拆分为去引号后的词向量。
///
/// 遇到展开、子 shell、分组、重定向、通配符、后台任务、注释、换行、未闭合引号或空步骤时返回 `None`。
pub fn command_steps(command: &str, shell: ShellFlavor) -> Option<Vec<Vec<String>>> {
    let chars: Vec<char> = command.chars().collect();
    let mut steps: Vec<Vec<String>> = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word: Option<String> = None;

    let end_word = |words: &mut Vec<String>, word: &mut Option<String>| {
        if let Some(w) = word.take() {
            words.push(w);
        }
    };
    let end_step = |steps: &mut Vec<Vec<String>>,
                    words: &mut Vec<String>,
                    word: &mut Option<String>|
     -> bool {
        end_word(words, word);
        if words.is_empty() {
            return false;
        }
        steps.push(std::mem::take(words));
        true
    };

    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == ' ' || c == '\t' {
            end_word(&mut words, &mut word);
        } else if c == '\'' {
            let mut j = i + 1;
            let mut inner = String::new();
            while j < chars.len() && chars[j] != '\'' {
                if chars[j] < ' ' || chars[j] == '\x7f' {
                    return None;
                }
                inner.push(chars[j]);
                j += 1;
            }
            if j >= chars.len() {
                return None;
            }
            let buf = word.get_or_insert_with(String::new);
            buf.push_str(&inner);
            i = j;
        } else if c == '"' {
            let mut j = i + 1;
            let mut inner = String::new();
            while j < chars.len() && chars[j] != '"' {
                let d = chars[j];
                let escaped = chars.get(j + 1).copied();
                if d == '\\'
                    && shell == ShellFlavor::Posix
                    && escaped.is_some_and(|e| matches!(e, '$' | '`' | '"' | '\\'))
                {
                    if let Some(e) = escaped {
                        inner.push(e);
                    }
                    j += 2;
                    continue;
                }
                if d == '$' || d == '`' || d == '!' || d < ' ' || d == '\x7f' {
                    return None;
                }
                inner.push(d);
                j += 1;
            }
            if j >= chars.len() {
                return None;
            }
            let buf = word.get_or_insert_with(String::new);
            buf.push_str(&inner);
            i = j;
        } else if c == '\\' && shell == ShellFlavor::Posix {
            let esc = next?;
            if esc < ' ' || esc == '\x7f' {
                return None;
            }
            let buf = word.get_or_insert_with(String::new);
            buf.push(esc);
            i += 1;
        } else if matches!(c, '&' | '|' | ';') {
            if c == '&' {
                if next != Some('&') {
                    return None;
                }
                i += 1;
            } else if c == '|' {
                if next == Some('&') {
                    return None;
                }
                if next == Some('|') {
                    i += 1;
                }
            } else if next == Some(';') {
                return None;
            }
            if !end_step(&mut steps, &mut words, &mut word) {
                return None;
            }
        } else if c < ' ' || c == '\x7f' || is_syntax_meta(c) || (c == '#' && word.is_none()) {
            return None;
        } else {
            let buf = word.get_or_insert_with(String::new);
            buf.push(c);
        }
        i += 1;
    }

    if end_step(&mut steps, &mut words, &mut word) {
        Some(steps)
    } else {
        None
    }
}

fn normalize_cmd_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let lower = base.to_ascii_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_owned()
}

fn step_risk_reason(words: &[String], shell: ShellFlavor) -> Option<&'static str> {
    let cmd = normalize_cmd_name(words.first()?);
    let args: Vec<String> = words[1..].iter().map(|w| w.to_ascii_lowercase()).collect();

    // 提权与动态执行
    if matches!(
        cmd.as_str(),
        "sudo" | "su" | "doas" | "runas" | "eval" | "exec" | "iex" | "invoke-expression"
    ) {
        return Some("包含提权或动态代码执行命令");
    }

    // 权限/属主变更与系统控制
    if matches!(
        cmd.as_str(),
        "chmod" | "chown" | "chgrp" | "icacls" | "takeown"
    ) {
        return Some("包含权限或属主修改命令");
    }
    if matches!(
        cmd.as_str(),
        "shutdown" | "reboot" | "halt" | "poweroff" | "restart-computer" | "stop-computer"
    ) {
        return Some("包含系统关机或重启命令");
    }
    if matches!(
        cmd.as_str(),
        "kill" | "pkill" | "killall" | "taskkill" | "stop-process"
    ) {
        return Some("包含进程终止命令");
    }

    // 磁盘/文件系统破坏性命令
    if matches!(cmd.as_str(), "dd" | "mkfs" | "format" | "diskpart") || cmd.starts_with("mkfs.") {
        return Some("包含磁盘格式化或底层写入命令");
    }

    // 文件/目录删除
    if matches!(cmd.as_str(), "rm" | "rmdir" | "del" | "erase" | "rd") {
        return Some("包含文件或目录删除命令");
    }
    if shell == ShellFlavor::PowerShell && matches!(cmd.as_str(), "remove-item" | "ri") {
        return Some("包含 PowerShell 文件或目录删除命令");
    }

    // Git 破坏性操作
    if cmd == "git" {
        if args.first().map(String::as_str) == Some("reset") && args.iter().any(|a| a == "--hard") {
            return Some("包含 git reset --hard（会丢弃未提交改动）");
        }
        if args.first().map(String::as_str) == Some("clean")
            && args.iter().any(|a| a.starts_with('-') && a.contains('f'))
        {
            return Some("包含 git clean -f（会永久删除未跟踪文件）");
        }
        if args.first().map(String::as_str) == Some("push")
            && args.iter().any(|a| {
                a == "--force" || a == "-f" || a == "--force-with-lease" || a.starts_with("-f")
            })
        {
            return Some("包含 git push --force（会改写远端历史）");
        }
    }

    // 危险解释器一行执行
    if matches!(cmd.as_str(), "sh" | "bash" | "zsh" | "fish" | "dash")
        && args.iter().any(|a| a == "-c")
    {
        return Some("通过子 shell 执行内联命令字符串");
    }
    if matches!(cmd.as_str(), "powershell" | "pwsh")
        && args
            .iter()
            .any(|a| matches!(a.as_str(), "-c" | "-command" | "-enc" | "-encodedcommand"))
    {
        return Some("通过 PowerShell 执行内联或编码命令");
    }

    None
}

/// 评估一条 shell 命令的风险等级与不安全子步骤。
pub fn inspect_command(command: &str, shell: ShellFlavor) -> CommandSafetyVerdict {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return CommandSafetyVerdict::unsafe_with("空命令无法判定安全", Vec::new());
    }
    let Some(steps) = command_steps(trimmed, shell) else {
        return CommandSafetyVerdict::unsafe_with(
            "包含展开、重定向、通配符或无法确定解析的语法",
            vec![trimmed.to_owned()],
        );
    };

    let mut unsafe_steps = Vec::new();
    let mut first_reason: Option<&'static str> = None;
    for step in &steps {
        if let Some(reason) = step_risk_reason(step, shell) {
            if first_reason.is_none() {
                first_reason = Some(reason);
            }
            unsafe_steps.push(step.join(" "));
        }
    }

    if let Some(reason) = first_reason {
        CommandSafetyVerdict::unsafe_with(reason, unsafe_steps)
    } else {
        CommandSafetyVerdict::safe()
    }
}

/// 从 `&&`/`||`/`;`/`|` 复合命令中筛选出可安全展示的子步骤。
pub fn safe_subcommands(command: &str, shell: ShellFlavor) -> Vec<String> {
    let Some(steps) = command_steps(command.trim(), shell) else {
        return Vec::new();
    };
    steps
        .into_iter()
        .filter(|step| step_risk_reason(step, shell).is_none())
        .map(|step| step.join(" "))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_plain_readonly_and_build_commands() {
        for cmd in [
            "ls -la",
            "git status",
            "cargo test --workspace",
            "pnpm dev",
            "echo \"hello world\"",
        ] {
            let v = inspect_command(cmd, ShellFlavor::Posix);
            assert!(v.is_safe, "expected safe for {cmd}, got {:?}", v);
        }
    }

    #[test]
    fn rejects_shell_expansions_redirections_globs_and_unterminated_quotes() {
        for cmd in [
            "echo $(whoami)",
            "echo `date`",
            "cat foo > bar",
            "rm *.log",
            "echo $HOME",
            "echo \"unterminated",
            "ls\nrm foo",
            "foo &",
            "a |& b",
        ] {
            let v = inspect_command(cmd, ShellFlavor::Posix);
            assert!(!v.is_safe, "expected unsafe for {cmd}");
        }
    }

    #[test]
    fn flags_destructive_and_privilege_commands_and_splits_safe_siblings() {
        let v = inspect_command("rm -rf dist && cargo test", ShellFlavor::Posix);
        assert!(!v.is_safe);
        assert_eq!(v.unsafe_steps, vec!["rm -rf dist"]);
        assert_eq!(
            safe_subcommands("rm -rf dist && cargo test", ShellFlavor::Posix),
            vec!["cargo test"]
        );

        assert!(!inspect_command("sudo apt update", ShellFlavor::Posix).is_safe);
        assert!(!inspect_command("git push --force origin main", ShellFlavor::Posix).is_safe);
        assert!(!inspect_command("git reset --hard HEAD~1", ShellFlavor::Posix).is_safe);
    }

    #[test]
    fn handles_powershell_literal_backslashes_and_destructive_cmdlets() {
        let safe_win = inspect_command(r"dir E:\bio_inf\arcpi", ShellFlavor::PowerShell);
        assert!(safe_win.is_safe, "unexpected unsafe: {:?}", safe_win);

        let del = inspect_command(
            r"Remove-Item -Recurse E:\temp\build",
            ShellFlavor::PowerShell,
        );
        assert!(!del.is_safe);
        assert!(del.reason.is_some());

        let enc = inspect_command("pwsh -EncodedCommand aGVsbG8=", ShellFlavor::PowerShell);
        assert!(!enc.is_safe);
    }
}
