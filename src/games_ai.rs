//! Built-in AI engines matching `qcgc.exe`:
//! - Connect4 (alpha-beta minimax)
//! - Reversi (alpha-beta minimax with positional weights)
//! - Chess (external UCI engine `stockfish`)
//! - Go (external GTP engine `gnugo --mode gtp --never-resign`)

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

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

    // Center-first ordering dramatically improves pruning.
    let mut ordered = valid;
    ordered.sort_by_key(|c| (*c as isize - 3).abs());

    for col in ordered {
        let mut next = *board;
        if let Some(row) = c4_drop(&mut next, col, player) {
            if c4_is_win(&next, row, col, player) {
                return Some(col);
            }
            let val = -c4_negamax(&next, search_depth - 1, i32::MIN + 1, i32::MAX - 1, opp);
            if val > best_val {
                best_val = val;
                best_col = col;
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

fn c4_negamax(b: &[[u8; C4_COLS]; C4_ROWS], depth: u8, mut alpha: i32, beta: i32, player: u8) -> i32 {
    let valid = c4_valid_cols(b);
    if depth == 0 || valid.is_empty() {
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
                -c4_negamax(&next, depth - 1, -beta, -alpha, opp)
            };
            if val > best {
                best = val;
            }
            if best > alpha {
                alpha = best;
            }
            if alpha >= beta {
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

pub fn reversi_best_move(b: &[[u8; 8]; 8], player: u8, depth: u8) -> Option<(usize, usize)> {
    let moves = reversi_valid_moves(b, player);
    if moves.is_empty() {
        return None;
    }
    let opp = if player == 1 { 2 } else { 1 };
    let search_depth = depth.clamp(1, 5);
    let mut best_mv = moves[0];
    let mut best_val = i32::MIN + 1;
    for (r, c) in moves {
        let next = rv_apply(b, r, c, player);
        let val = -rv_negamax(&next, search_depth - 1, i32::MIN + 1, i32::MAX - 1, opp, false);
        if val > best_val {
            best_val = val;
            best_mv = (r, c);
        }
    }
    Some(best_mv)
}

fn rv_negamax(b: &[[u8; 8]; 8], depth: u8, mut alpha: i32, beta: i32, player: u8, passed: bool) -> i32 {
    if depth == 0 {
        return rv_score(b, player);
    }
    let opp = if player == 1 { 2 } else { 1 };
    let moves = reversi_valid_moves(b, player);
    if moves.is_empty() {
        if passed {
            return rv_score(b, player);
        }
        return -rv_negamax(b, depth - 1, -beta, -alpha, opp, true);
    }
    let mut best = i32::MIN + 1;
    for (r, c) in moves {
        let next = rv_apply(b, r, c, player);
        let val = -rv_negamax(&next, depth - 1, -beta, -alpha, opp, false);
        if val > best {
            best = val;
        }
        if best > alpha {
            alpha = best;
        }
        if alpha >= beta {
            break;
        }
    }
    best
}

// ============================================================================
// External Chess (UCI / stockfish) & Go (GTP / gnugo) engine drivers
// ============================================================================

pub fn chess_uci_best_move(fen: &str, elo: Option<u32>, movetime_ms: u32) -> anyhow::Result<String> {
    let mut child = Command::new("stockfish")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| anyhow::anyhow!("Failed to launch stockfish (install stockfish package): {e}"))?;

    let mut stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("no stdin"))?;
    let stdout = child.stdout.take().ok_or_else(|| anyhow::anyhow!("no stdout"))?;
    let mut reader = BufReader::new(stdout);

    writeln!(stdin, "uci")?;
    if let Some(e) = elo {
        writeln!(stdin, "setoption name UCI_LimitStrength value true")?;
        writeln!(stdin, "setoption name UCI_Elo value {e}")?;
    }
    writeln!(stdin, "isready")?;
    writeln!(stdin, "position fen {fen}")?;
    writeln!(stdin, "go movetime {movetime_ms}")?;
    stdin.flush()?;

    let mut line = String::new();
    let mut best = String::new();
    while reader.read_line(&mut line)? > 0 {
        if let Some(rest) = line.strip_prefix("bestmove ") {
            best = rest.split_whitespace().next().unwrap_or("").to_string();
            break;
        }
        line.clear();
    }
    let _ = writeln!(stdin, "quit");
    let _ = child.wait();
    Ok(best)
}

pub fn go_gtp_genmove(boardsize: u32, level: u32, color: &str, moves: &[(String, String)]) -> anyhow::Result<String> {
    let mut child = Command::new("gnugo")
        .args(["--mode", "gtp", "--never-resign"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| anyhow::anyhow!("Failed to launch gnugo (install gnugo package): {e}"))?;

    let mut stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("no stdin"))?;
    let stdout = child.stdout.take().ok_or_else(|| anyhow::anyhow!("no stdout"))?;
    let mut reader = BufReader::new(stdout);

    let mut send_cmd = |cmd: &str| -> anyhow::Result<String> {
        writeln!(stdin, "{cmd}")?;
        stdin.flush()?;
        let mut resp = String::new();
        let mut buf = String::new();
        while reader.read_line(&mut buf)? > 0 {
            if buf.trim().is_empty() {
                break;
            }
            resp.push_str(&buf);
            buf.clear();
        }
        Ok(resp.trim().trim_start_matches('=').trim().to_string())
    };

    let _ = send_cmd(&format!("boardsize {boardsize}"))?;
    let _ = send_cmd(&format!("level {level}"))?;
    for (c, coord) in moves {
        let _ = send_cmd(&format!("play {c} {coord}"))?;
    }
    let mv = send_cmd(&format!("genmove {color}"))?;
    let _ = send_cmd("quit");
    let _ = child.wait();
    Ok(mv)
}
