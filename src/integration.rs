//! Session-local Shell hooks. User rc files are sourced, never edited.
use anyhow::Result;
use std::path::Path;

pub const ZSH_RC: &str = r#"ZDOTDIR=${MANTASH_USER_ZDOTDIR:-$HOME}
# /etc/zshrc runs before this file and derives HISTFILE from the overridden
# ZDOTDIR, sending history into the integration directory. Restore the user's
# real history file here, before their rc files run, so explicit user
# HISTFILE settings still win.
if [[ -z "$HISTFILE" || "$HISTFILE" == "$MANTASH_INTEGRATION_DIR"/.zsh_history ]]; then
  HISTFILE="${ZDOTDIR:-$HOME}/.zsh_history"
fi
[[ -r "$ZDOTDIR/.zshrc" ]] && source "$ZDOTDIR/.zshrc"
# Match terminal grapheme display when moving across combining characters.
setopt COMBINING_CHARS
function _mantash_preexec() {
  printf '\033]777;mantash-cursor;%s;running\007' "$MANTASH_HISTORY_TOKEN"
  [[ "$1" == ' '* ]] && return
  printf '\033]777;mantash;%s;%s;%s\007' "$MANTASH_HISTORY_TOKEN" "$(printf '%s' "$1" | base64 | tr -d '\r\n')" "$(printf '%s' "$PWD" | base64 | tr -d '\r\n')"
}
autoload -Uz add-zsh-hook
add-zsh-hook preexec _mantash_preexec
_mantash_prompt_end="%{"$'\e]777;mantash-cursor;'"$MANTASH_HISTORY_TOKEN"$';ready\a'"%}"
function _mantash_precmd() {
  # Only SSH plain prompts get a default color; explicit theme colors win.
  # Prompt escapes have zero display width and reset before command input.
  if [[ ${_mantash_ssh_prompt_color:-0} == 1 && -n "$PROMPT" ]]; then
    case "$PROMPT" in
      *'%F'*|*'%f'*|*'%K'*|*'%k'*|*$'\e['*) ;;
      *) PROMPT="%F{cyan}${PROMPT}%f" ;;
    esac
  fi
  [[ "$PROMPT" == *"$_mantash_prompt_end" ]] || PROMPT="${PROMPT}${_mantash_prompt_end}"
  printf '\033]777;mantash;%s;;%s\007' "$MANTASH_HISTORY_TOKEN" "$(printf '%s' "$PWD" | base64 | tr -d '\r\n')"
}
add-zsh-hook precmd _mantash_precmd
# Session-local defaults; explicit aliases/functions and command-line overrides win.
if [[ "$(whence -w vim 2>/dev/null)" == 'vim: command' ]]; then function vim { command vim -c 'set mouse=a' "$@"; }; fi
if [[ "$(whence -w nvim 2>/dev/null)" == 'nvim: command' ]]; then function nvim { command nvim -c 'set mouse=a' "$@"; }; fi
if [[ "$(whence -w vi 2>/dev/null)" == 'vi: command' ]] && command vi --version 2>/dev/null | command grep -q 'VIM'; then function vi { command vi -c 'set mouse=a' "$@"; }; fi
if [[ "$(whence -w nano 2>/dev/null)" == 'nano: command' ]]; then function nano {
  if [[ "$(whence -p nano)" == /usr/bin/nano && "$(command uname -s)" == Darwin ]]; then
    # macOS nano is Pico: its own xterm mouse decoder is gated on DISPLAY.
    printf '\033[?1006l\033[?1005l'
    DISPLAY="${DISPLAY:-:0}" command nano -m "$@"
  else
    command nano -m "$@"
  fi
}; fi
"#;
pub const ZSH_ENV: &str = r#"[[ -r "${MANTASH_USER_ZDOTDIR:-$HOME}/.zshenv" ]] && source "${MANTASH_USER_ZDOTDIR:-$HOME}/.zshenv"
ZDOTDIR=$MANTASH_INTEGRATION_DIR
"#;
pub const BASH_RC: &str = r#"[[ -r "$HOME/.bashrc" ]] && source "$HOME/.bashrc"
_mantash_ready=0
_mantash_history_line=$(HISTTIMEFORMAT= builtin history 1)
_mantash_history_line="${_mantash_history_line#"${_mantash_history_line%%[![:space:]]*}"}"
_mantash_last_history="${_mantash_history_line%%[[:space:]]*}"
_mantash_prompt_end='\[\e]777;mantash-cursor;'"$MANTASH_HISTORY_TOKEN"';ready\a\]'
_mantash_cursor_supported=0
_mantash_prompt() {
  # SSH-only fallback for plain PS1; keep existing ANSI prompt themes intact.
  # Readline must not count the color sequences as editable columns.
  if [[ ${_mantash_ssh_prompt_color:-0} == 1 && -n "$PS1" ]]; then
    case "$PS1" in
      *'\e['*|*'\E['*|*'\033['*|*'\x1b['*|*'\x1B['*|*$'\e['*) ;;
      *) PS1='\[\e[36m\]'"${PS1}"'\[\e[39m\]' ;;
    esac
  fi
  if [[ $_mantash_cursor_supported == 1 && "$PS1" != *"$_mantash_prompt_end" ]]; then PS1="${PS1}${_mantash_prompt_end}"; fi
  printf '\033]777;mantash;%s;;%s\007' "$MANTASH_HISTORY_TOKEN" "$(printf '%s' "$PWD" | base64 | tr -d '\r\n')"
  _mantash_ready=1
}
_mantash_preexec() {
  [[ $_mantash_ready == 1 && "$BASH_COMMAND" != _mantash_prompt* && "$BASH_COMMAND" != *PROMPT_COMMAND* ]] || return
  _mantash_ready=0
  printf '\033]777;mantash-cursor;%s;running\007' "$MANTASH_HISTORY_TOKEN"
  local _mantash_line _mantash_number
  _mantash_line=$(HISTTIMEFORMAT= builtin history 1)
  _mantash_line="${_mantash_line#"${_mantash_line%%[![:space:]]*}"}"
  _mantash_number="${_mantash_line%%[[:space:]]*}"
  [[ -z "$_mantash_number" || "$_mantash_number" == "$_mantash_last_history" ]] && return
  _mantash_last_history=$_mantash_number
  _mantash_line="${_mantash_line#"$_mantash_number"  }"
  [[ -z "$_mantash_line" || "$_mantash_line" == ' '* ]] && return
  printf '\033]777;mantash;%s;%s;%s\007' "$MANTASH_HISTORY_TOKEN" "$(printf '%s' "$_mantash_line" | base64 | tr -d '\r\n')" "$(printf '%s' "$PWD" | base64 | tr -d '\r\n')"
}
if declare -p PROMPT_COMMAND 2>/dev/null | grep -q 'declare -a'; then
  PROMPT_COMMAND+=(_mantash_prompt)
else
  PROMPT_COMMAND="${PROMPT_COMMAND:+$PROMPT_COMMAND; }_mantash_prompt"
fi
if [[ -z "$(trap -p DEBUG)" ]]; then
  trap '_mantash_preexec' DEBUG
  _mantash_cursor_supported=1
fi
if [[ "$(type -t vim)" == file ]]; then function vim { command vim -c 'set mouse=a' "$@"; }; fi
if [[ "$(type -t nvim)" == file ]]; then function nvim { command nvim -c 'set mouse=a' "$@"; }; fi
if [[ "$(type -t vi)" == file ]] && command vi --version 2>/dev/null | command grep -q 'VIM'; then function vi { command vi -c 'set mouse=a' "$@"; }; fi
if [[ "$(type -t nano)" == file ]]; then function nano {
  if [[ "$(type -P nano)" == /usr/bin/nano && "$(command uname -s)" == Darwin ]]; then
    # macOS nano is Pico: its own xterm mouse decoder is gated on DISPLAY.
    printf '\033[?1006l\033[?1005l'
    DISPLAY="${DISPLAY:-:0}" command nano -m "$@"
  else
    command nano -m "$@"
  fi
}; fi
"#;
/// Local Windows Bash only: remove Git for Windows' default leading blank row.
/// Keep the OSC title and the two-line prompt; custom Git prompt files take precedence.
pub const GIT_BASH_PROMPT: &str = r#"
if [[ "$OSTYPE" == msys* && ! -f "$HOME/.config/git/git-prompt.sh" ]]; then
  _mantash_git_title='\[\033]0;$TITLEPREFIX:$PWD\007\]'
  _mantash_git_prefix="${_mantash_git_title}"'\n\[\033[32m\]\u@\h '
  if [[ "$PS1" == "$_mantash_git_prefix"* ]]; then
    PS1="${_mantash_git_title}"'\[\033[32m\]\u@\h '"${PS1#"$_mantash_git_prefix"}"
  fi
  unset _mantash_git_title _mantash_git_prefix
fi
"#;

pub const POWERSHELL_RC: &str = r#"if (Get-Module -ListAvailable PSReadLine) {
  Import-Module PSReadLine
  $mantashPreviousHandler = (Get-PSReadLineOption).AddToHistoryHandler
  Set-PSReadLineOption -AddToHistoryHandler ({
    param([string]$line)
    [Console]::Write("$([char]27)]777;mantash-cursor;$env:MANTASH_HISTORY_TOKEN;running$([char]7)")
    $decision = if ($mantashPreviousHandler) { $mantashPreviousHandler.Invoke($line) } else { $true }
    $persistable = if ($decision -is [bool]) { $decision } else { "$decision" -eq 'MemoryAndFile' }
    if ($persistable -and $line -and -not $line.StartsWith(' ') -and $line -notmatch '(?i)password|secret|token|credential|api.?key') {
      $command = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($line))
      $directory = if ($PWD.Provider.Name -eq 'FileSystem') { [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($PWD.Path)) } else { '' }
      [Console]::Write("$([char]27)]777;mantash;$env:MANTASH_HISTORY_TOKEN;$command;$directory$([char]7)")
      if ($env:OS -eq 'Windows_NT' -and $directory -and $line -match '^([a-zA-Z][a-zA-Z0-9_.-]*)(?:\s|$)') {
        $Host.UI.RawUI.WindowTitle = "mantash-cwd;$env:MANTASH_HISTORY_TOKEN;$($Matches[1]);$($PWD.Path)"
      }
    }
    return $decision
  }.GetNewClosure())
}
$mantashCursorEnabled=[bool](Get-Module PSReadLine)
if (Test-Path Function:\prompt) {
  $mantashSavedPrompt = (Get-Item Function:\prompt).ScriptBlock
  Set-Item Function:global:prompt ({
    $mantashPromptText = & $mantashSavedPrompt
    $mantashDirectory = if ($PWD.Provider.Name -eq 'FileSystem') { [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($PWD.Path)) } else { '' }
    [Console]::Write("$([char]27)]777;mantash;$env:MANTASH_HISTORY_TOKEN;;$mantashDirectory$([char]7)")
    if ($env:OS -eq 'Windows_NT' -and $mantashDirectory) {
      $Host.UI.RawUI.WindowTitle = "mantash-cwd;$env:MANTASH_HISTORY_TOKEN;;$($PWD.Path)"
    }
    if ($mantashCursorEnabled) { return "$mantashPromptText$([char]27)]777;mantash-cursor;$env:MANTASH_HISTORY_TOKEN;ready$([char]7)" }
    return $mantashPromptText
  }.GetNewClosure())
}
foreach ($mantashEditor in @('vim','nvim','nano')) {
  $mantashFound=Get-Command $mantashEditor -ErrorAction SilentlyContinue
  if ($mantashFound -and $mantashFound.CommandType -eq 'Application') {
    $mantashEditorPath=$mantashFound.Source
    $mantashEditorFlags=if ($mantashEditor -eq 'nano') { @('-m') } else { @('-c','set mouse=a') }
    Set-Item ("Function:global:"+$mantashEditor) ({ & $mantashEditorPath @mantashEditorFlags @args }.GetNewClosure())
  }
}
"#;

/// CMD expands $E only when drawing its prompt, keeping the marker out of command input.
pub fn cmd_prompt(original: &str, token: &str) -> String {
    format!(r"{original}$E]777;mantash-cursor;{token};ready$E\$E]2;mantash-cwd;{token};;$P$E\")
}

/// Shell-quote a literal argument without expansion or command substitution.
pub fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Write only MantaSH-owned hook files. Nonces are passed through the child environment.
pub fn write_local(directory: &Path) -> Result<()> {
    std::fs::create_dir_all(directory)?;
    let bash_rc = if cfg!(windows) {
        format!("{BASH_RC}{GIT_BASH_PROMPT}")
    } else {
        BASH_RC.to_string()
    };
    for (name, text) in [
        (".zshenv", ZSH_ENV),
        (".zshrc", ZSH_RC),
        ("bash.rc", bash_rc.as_str()),
        ("powershell.ps1", POWERSHELL_RC),
    ] {
        std::fs::write(directory.join(name), text)?;
    }
    for (filename, suffix) in [(".zprofile", ".zprofile"), (".zlogin", ".zlogin")] {
        std::fs::write(
            directory.join(filename),
            format!(
                "[[ -r \"${{MANTASH_USER_ZDOTDIR:-$HOME}}/{suffix}\" ]] && source \"${{MANTASH_USER_ZDOTDIR:-$HOME}}/{suffix}\"\nZDOTDIR=$MANTASH_INTEGRATION_DIR\n"
            ),
        )?;
    }
    Ok(())
}

/// Start the remote user's shell with ephemeral hooks. SFTP availability is not required.
pub fn remote_command(token: &str) -> String {
    format!(
        r#"export MANTASH_HISTORY_TOKEN={token}
export MANTASH_USER_ZDOTDIR="${{ZDOTDIR:-$HOME}}"
mantash_tmp=$(mktemp -d "${{TMPDIR:-/tmp}}/mantash.XXXXXXXX") || exec "${{SHELL:-/bin/sh}}" -l
export MANTASH_INTEGRATION_DIR="$mantash_tmp"
trap 'rm -f -- "$mantash_tmp/.zshenv" "$mantash_tmp/.zshrc" "$mantash_tmp/bash.rc"; rmdir -- "$mantash_tmp"' EXIT
case "${{SHELL##*/}}" in
zsh) printf '%s' {zsh_env} > "$mantash_tmp/.zshenv"; printf '%s' {zsh_rc} > "$mantash_tmp/.zshrc"; ZDOTDIR="$mantash_tmp" "$SHELL" -i ;;
bash) printf '%s' {bash_rc} > "$mantash_tmp/bash.rc"; "$SHELL" --rcfile "$mantash_tmp/bash.rc" -i ;;
*) "${{SHELL:-/bin/sh}}" -l ;;
esac
"#,
        token = quote(token),
        zsh_env = quote(ZSH_ENV),
        zsh_rc = quote(&format!("_mantash_ssh_prompt_color=1\n{ZSH_RC}")),
        bash_rc = quote(&format!("_mantash_ssh_prompt_color=1\n{BASH_RC}"))
    )
}
