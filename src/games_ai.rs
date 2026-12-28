//! Built-in AI engines matching `qcgc.exe`:
//! - Connect4 (alpha-beta minimax with deadline & exact draw score)
//! - Reversi (alpha-beta minimax with positional weights & exact endgame disc count diff)
//! - Chess (external UCI engine `stockfish` / `stockfish.exe`, sanitized + timeout + kill guard)
//! - Go (external GTP engine `gnugo` / `gnugo.exe`, sanitized + timeout + kill guard)

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const SEARCH_BUDGET: Duration = Duration::from_secs(2);

// ============================================================================
// Connect 4 (7 columns x 6 rows, alpha-beta search)
// ============================================================================

const C4_COLS: usize = 7;
const C4_ROWS: usize = 6;

pub fn connect4_best_move(board: &[[u8; C4_COLS]; C4_ROWS], player: u8, depth: u8) -> Option<usize> {
    let valid = c4_valid_cols(board);
    if valid.is_empty() {
        return None;
    }
    let mut best_col = valid[0];
    let mut best_val = i32::MIN + 1;
    let opp = if player == 1 { 2 } else { 1 };
    let search_depth = depth.clamp(1, 7);
    let deadline = Instant::now() + SEARCH_BUDGET;

    let mut ordered = valid;
    ordered.sort_by_key(|c| (*c as isize - 3).abs());

    for col in ordered {
        let mut next = *board;
        if let Some(row) = c4_drop(&mut next, col, player) {
            if c4_is_win(&next, row, col, player) {
                return Some(col);
            }
            let val = -c4_negamax(&next, search_depth - 1, i32::MIN + 1, i32::MAX - 1, opp, deadline);
            if val > best_val {
                best_val = val;
                best_col = col;
            }
            if Instant::now() >= deadline {
                break;
            }
        }
    }
    Some(best_col)
}

fn c4_valid_cols(board: &[[u8; C4_COLS]; C4_ROWS]) -> Vec<usize> {
    (0..C4_COLS).filter(|&c| board[0][c] == 0).collect()
}

fn c4_drop(board: &mut [[u8; C4_COLS]; C4_ROWS], col: usize, player: u8) -> Option<usize> {
    for r in (0..C4_ROWS).rev() {
        if board[r][col] == 0 {
            board[r][col] = player;
            return Some(r);
        }
    }
    None
}

fn c4_is_win(b: &[[u8; C4_COLS]; C4_ROWS], row: usize, col: usize, p: u8) -> bool {
    let dirs = [(0isize, 1isize), (1, 0), (1, 1), (1, -1)];
    for (dr, dc) in dirs {
        let mut count = 1;
        for sign in [-1isize, 1isize] {
            let mut r = row as isize + dr * sign;
            let mut c = col as isize + dc * sign;
            while r >= 0 && r < C4_ROWS as isize && c >= 0 && c < C4_COLS as isize && b[r as usize][c as usize] == p {
                count += 1;
                r += dr * sign;
                c += dc * sign;
            }
        }
        if count >= 4 {
            return true;
        }
    }
    false
}

fn c4_score(b: &[[u8; C4_COLS]; C4_ROWS], player: u8) -> i32 {
    let opp = if player == 1 { 2 } else { 1 };
    let mut score = 0;
    for r in 0..C4_ROWS {
        if b[r][3] == player {
            score += 3;
        } else if b[r][3] == opp {
            score -= 3;
        }
    }
    let eval_win = |w: [u8; 4]| -> i32 {
        let pc = w.iter().filter(|&&x| x == player).count();
        let oc = w.iter().filter(|&&x| x == opp).count();
        let ec = w.iter().filter(|&&x| x == 0).count();
        if pc == 4 { 10000 }
        else if pc == 3 && ec == 1 { 50 }
        else if pc == 2 && ec == 2 { 10 }
        else if oc == 3 && ec == 1 { -80 }
        else { 0 }
    };
    for r in 0..C4_ROWS {
        for c in 0..C4_COLS - 3 {
            score += eval_win([b[r][c], b[r][c + 1], b[r][c + 2], b[r][c + 3]]);
        }
    }
    for r in 0..C4_ROWS - 3 {
        for c in 0..C4_COLS {
            score += eval_win([b[r][c], b[r + 1][c], b[r + 2][c], b[r + 3][c]]);
            if c < C4_COLS - 3 {
                score += eval_win([b[r][c], b[r + 1][c + 1], b[r + 2][c + 2], b[r + 3][c + 3]]);
            }
            if c >= 3 {
                score += eval_win([b[r][c], b[r + 1][c - 1], b[r + 2][c - 2], b[r + 3][c - 3]]);
            }
        }
    }
    score
}

fn c4_negamax(
    b: &[[u8; C4_COLS]; C4_ROWS],
    depth: u8,
    mut alpha: i32,
    beta: i32,
    player: u8,
    deadline: Instant,
) -> i32 {
    let valid = c4_valid_cols(b);
    if valid.is_empty() {
        return 0; // Draw
    }
    if depth == 0 || Instant::now() >= deadline {
        return c4_score(b, player);
    }
    let opp = if player == 1 { 2 } else { 1 };
    let mut best = i32::MIN + 1;
    let mut ordered = valid;
    ordered.sort_by_key(|c| (*c as isize - 3).abs());
    for col in ordered {
        let mut next = *b;
        if let Some(row) = c4_drop(&mut next, col, player) {
            let val = if c4_is_win(&next, row, col, player) {
                100_000 + depth as i32
            } else {
                -c4_negamax(&next, depth - 1, -beta, -alpha, opp, deadline)
            };
            if val > best {
                best = val;
            }
            if best > alpha {
                alpha = best;
            }
            if alpha >= beta || Instant::now() >= deadline {
                break;
            }
        }
    }
    best
}

// ============================================================================
// Reversi / Othello (8x8, alpha-beta search)
// ============================================================================

const RV_WEIGHTS: [[i32; 8]; 8] = [
    [120, -20, 20, 5, 5, 20, -20, 120],
    [-20, -40, -5, -5, -5, -5, -40, -20],
    [20, -5, 15, 3, 3, 15, -5, 20],
    [5, -5, 3, 3, 3, 3, -5, 5],
    [5, -5, 3, 3, 3, 3, -5, 5],
    [20, -5, 15, 3, 3, 15, -5, 20],
    [-20, -40, -5, -5, -5, -5, -40, -20],
    [120, -20, 20, 5, 5, 20, -20, 120],
];

const DIRS8: [(isize, isize); 8] = [
    (-1, -1), (-1, 0), (-1, 1), (0, -1),
    (0, 1), (1, -1), (1, 0), (1, 1),
];

pub fn reversi_valid_moves(b: &[[u8; 8]; 8], player: u8) -> Vec<(usize, usize)> {
    let mut moves = Vec::new();
    for r in 0..8 {
        for c in 0..8 {
            if b[r][c] == 0 && rv_can_flip(b, r, c, player) {
                moves.push((r, c));
            }
        }
    }
    moves
}

fn rv_can_flip(b: &[[u8; 8]; 8], row: usize, col: usize, player: u8) -> bool {
    let opp = if player == 1 { 2 } else { 1 };
    for (dr, dc) in DIRS8 {
        let mut r = row as isize + dr;
        let mut c = col as isize + dc;
        let mut saw_opp = false;
        while (0..8).contains(&r) && (0..8).contains(&c) {
            let cell = b[r as usize][c as usize];
            if cell == opp {
                saw_opp = true;
            } else if cell == player {
                if saw_opp {
                    return true;
                }
                break;
            } else {
                break;
            }
            r += dr;
            c += dc;
        }
    }
    false
}

fn rv_apply(b: &[[u8; 8]; 8], row: usize, col: usize, player: u8) -> [[u8; 8]; 8] {
    let mut out = *b;
    out[row][col] = player;
    let opp = if player == 1 { 2 } else { 1 };
    for (dr, dc) in DIRS8 {
        let mut r = row as isize + dr;
        let mut c = col as isize + dc;
        let mut line = Vec::new();
        while (0..8).contains(&r) && (0..8).contains(&c) {
            let cell = out[r as usize][c as usize];
            if cell == opp {
                line.push((r as usize, c as usize));
            } else if cell == player {
                for (fr, fc) in line {
                    out[fr][fc] = player;
                }
                break;
            } else {
                break;
            }
            r += dr;
            c += dc;
        }
    }
    out
}

fn rv_score(b: &[[u8; 8]; 8], player: u8) -> i32 {
    let opp = if player == 1 { 2 } else { 1 };
    let mut score = 0;
    for r in 0..8 {
        for c in 0..8 {
            if b[r][c] == player {
                score += RV_WEIGHTS[r][c];
            } else if b[r][c] == opp {
                score -= RV_WEIGHTS[r][c];
            }
        }
    }
    let mob = reversi_valid_moves(b, player).len() as i32 - reversi_valid_moves(b, opp).len() as i32;
    score + mob * 5
}

fn rv_terminal_score(b: &[[u8; 8]; 8], player: u8) -> i32 {
    let opp = if player == 1 { 2 } else { 1 };
    let mut diff = 0i32;
    for row in b {
        for &cell in row {
            if cell == player {
                diff += 1;
            } else if cell == opp {
                diff -= 1;
            }
        }
    }
    diff * 1000
}

pub fn reversi_best_move(b: &[[u8; 8]; 8], player: u8, depth: u8) -> Option<(usize, usize)> {
    let moves = reversi_valid_moves(b, player);
    if moves.is_empty() {
        return None;
    }
    let opp = if player == 1 { 2 } else { 1 };
    let search_depth = depth.clamp(1, 5);
    let deadline = Instant::now() + SEARCH_BUDGET;
    let mut best_mv = moves[0];
    let mut best_val = i32::MIN + 1;
    for (r, c) in moves {
        let next = rv_apply(b, r, c, player);
        let val = -rv_negamax(&next, search_depth - 1, i32::MIN + 1, i32::MAX - 1, opp, false, deadline);
        if val > best_val {
            best_val = val;
            best_mv = (r, c);
        }
        if Instant::now() >= deadline {
            break;
        }
    }
    Some(best_mv)
}

fn rv_negamax(
    b: &[[u8; 8]; 8],
    depth: u8,
    mut alpha: i32,
    beta: i32,
    player: u8,
    passed: bool,
    deadline: Instant,
) -> i32 {
    if depth == 0 || Instant::now() >= deadline {
        return rv_score(b, player);
    }
    let opp = if player == 1 { 2 } else { 1 };
    let moves = reversi_valid_moves(b, player);
    if moves.is_empty() {
        if passed {
            return rv_terminal_score(b, player);
        }
        return -rv_negamax(b, depth - 1, -beta, -alpha, opp, true, deadline);
    }
    let mut best = i32::MIN + 1;
    for (r, c) in moves {
        let next = rv_apply(b, r, c, player);
        let val = -rv_negamax(&next, depth - 1, -beta, -alpha, opp, false, deadline);
        if val > best {
            best = val;
        }
        if best > alpha {
            alpha = best;
        }
        if alpha >= beta || Instant::now() >= deadline {
            break;
        }
    }
    best
}

// ============================================================================
// External Chess (UCI / stockfish) & Go (GTP / gnugo) engine drivers
// ============================================================================

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(crate) fn sanitize_fen(raw: &str) -> anyhow::Result<&str> {
    let fen = raw.trim();
    if fen.is_empty() || fen.len() > 256 {
        anyhow::bail!("Invalid FEN length");
    }
    if !fen.bytes().all(|b| matches!(b, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b' ' | b'-')) {
        anyhow::bail!("Invalid characters in FEN");
    }
    Ok(fen)
}

pub(crate) fn sanitize_gtp_color(raw: &str) -> anyhow::Result<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "black" | "b" => Ok("black"),
        "white" | "w" => Ok("white"),
        _ => anyhow::bail!("Invalid GTP color"),
    }
}

pub(crate) fn sanitize_gtp_coord(raw: &str) -> anyhow::Result<String> {
    let c = raw.trim().to_ascii_lowercase();
    if c == "pass" {
        return Ok(c);
    }
    let mut chars = c.chars();
    let Some(col) = chars.next() else {
        anyhow::bail!("Empty GTP coordinate");
    };
    let rest: String = chars.collect();
    if !matches!(col, 'a'..='t') || rest.is_empty() || rest.len() > 2 || !rest.bytes().all(|b| b.is_ascii_digit()) {
        anyhow::bail!("Invalid GTP coordinate");
    }
    Ok(c)
}

fn spawn_line_reader(stdout: std::process::ChildStdout) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("qcgc-ai-stdout".into())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                if tx.send(std::mem::take(&mut line)).is_err() {
                    break;
                }
            }
        })
        .ok();
    rx
}

fn stockfish_bin() -> &'static str {
    if cfg!(windows) { "stockfish.exe" } else { "stockfish" }
}

fn gnugo_bin() -> &'static str {
    if cfg!(windows) { "gnugo.exe" } else { "gnugo" }
}

pub fn chess_uci_best_move(fen: &str, elo: Option<u32>, movetime_ms: u32) -> anyhow::Result<String> {
    let clean_fen = sanitize_fen(fen)?;
    let clamped_ms = movetime_ms.clamp(50, 10_000);
    let mut child = ChildGuard(
        Command::new(stockfish_bin())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| anyhow::anyhow!("Failed to launch stockfish: {e}"))?,
    );

    let mut stdin = child.0.stdin.take().ok_or_else(|| anyhow::anyhow!("no stdin"))?;
    let stdout = child.0.stdout.take().ok_or_else(|| anyhow::anyhow!("no stdout"))?;
    let rx = spawn_line_reader(stdout);

    let deadline = Instant::now() + Duration::from_millis(clamped_ms as u64 + 4000);
    let recv_line = |rx: &mpsc::Receiver<String>| -> anyhow::Result<String> {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            anyhow::bail!("UCI engine timed out");
        }
        rx.recv_timeout(rem).map_err(|_| anyhow::anyhow!("UCI engine closed or timed out"))
    };

    writeln!(stdin, "uci")?;
    if let Some(e) = elo {
        writeln!(stdin, "setoption name UCI_LimitStrength value true")?;
        writeln!(stdin, "setoption name UCI_Elo value {}", e.clamp(1320, 3190))?;
    }
    writeln!(stdin, "isready")?;
    stdin.flush()?;

    loop {
        let line = recv_line(&rx)?;
        if line.trim() == "readyok" {
            break;
        }
    }

    writeln!(stdin, "position fen {clean_fen}")?;
    writeln!(stdin, "go movetime {clamped_ms}")?;
    stdin.flush()?;

    let best;
    loop {
        let line = recv_line(&rx)?;
        if let Some(rest) = line.strip_prefix("bestmove ") {
            best = rest.split_whitespace().next().unwrap_or("").to_string();
            break;
        }
    }
    let _ = writeln!(stdin, "quit");
    let _ = stdin.flush();
    Ok(best)
}

pub fn go_gtp_genmove(
    boardsize: u32,
    level: u32,
    color: &str,
    moves: &[(String, String)],
) -> anyhow::Result<String> {
    let clean_color = sanitize_gtp_color(color)?;
    let size = boardsize.clamp(5, 19);
    let lvl = level.clamp(1, 10);
    let mut clean_moves = Vec::with_capacity(moves.len());
    for (c, coord) in moves {
        clean_moves.push((sanitize_gtp_color(c)?, sanitize_gtp_coord(coord)?));
    }

    let mut child = ChildGuard(
        Command::new(gnugo_bin())
            .args(["--mode", "gtp", "--never-resign"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| anyhow::anyhow!("Failed to launch gnugo: {e}"))?,
    );

    let mut stdin = child.0.stdin.take().ok_or_else(|| anyhow::anyhow!("no stdin"))?;
    let stdout = child.0.stdout.take().ok_or_else(|| anyhow::anyhow!("no stdout"))?;
    let rx = spawn_line_reader(stdout);
    let deadline = Instant::now() + Duration::from_secs(10);

    let mut send_cmd = |cmd: &str| -> anyhow::Result<String> {
        writeln!(stdin, "{cmd}")?;
        stdin.flush()?;
        let mut resp = String::new();
        loop {
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                anyhow::bail!("GTP engine timed out");
            }
            let buf = rx
                .recv_timeout(rem)
                .map_err(|_| anyhow::anyhow!("GTP engine closed or timed out"))?;
            if buf.trim().is_empty() {
                break;
            }
            resp.push_str(&buf);
        }
        Ok(resp.trim().trim_start_matches('=').trim().to_string())
    };

    let _ = send_cmd(&format!("boardsize {size}"))?;
    let _ = send_cmd(&format!("level {lvl}"))?;
    for (c, coord) in clean_moves {
        let _ = send_cmd(&format!("play {c} {coord}"))?;
    }
    let mv = send_cmd(&format!("genmove {clean_color}"))?;
    let _ = writeln!(stdin, "quit");
    let _ = stdin.flush();
    Ok(mv)
}
