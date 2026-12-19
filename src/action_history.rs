use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime};

use crate::automation::{force_foreground_window, send_hotkey, IS_DICTATION_ACTIVE, VIRTUAL_KEY};
use crate::commands::execute_system_actions;
use crate::types::AgentAction;

#[cfg(windows)]
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
#[cfg(windows)]
use crate::window_util::is_window_hung;

/// Opérations de compensation inversibles (Undo / Redo)
#[derive(Clone, Debug)]
pub enum UndoOperation {
    CloseWindow(isize),
    CloseTab {
        target_hwnd: Option<isize>,
    },
    ReopenTab {
        target_hwnd: Option<isize>,
    },
    NavigateBack {
        target_hwnd: Option<isize>,
    },
    NavigateForward {
        target_hwnd: Option<isize>,
    },
    RevertText {
        target_hwnd: Option<isize>,
    },
    RedoText {
        target_hwnd: Option<isize>,
    },
    ScrollOpposite {
        direction: String,
        amount: i32,
        target_hwnd: Option<isize>,
    },
    CloseFloatingCard(String),
    ActivateDictation,
    DeactivateDictation,
    MuteAudio,
    UnmuteAudio,
    CustomPrompt(String),
}

/// Cliché préventif du contenu d'un champ ou document avant modification
#[derive(Clone, Debug)]
pub struct DraftSnapshot {
    pub timestamp: Instant,
    pub wall_time: SystemTime,
    pub window_title: String,
    pub target_hwnd: Option<isize>,
    pub text_content: String,
}

/// Transaction regroupant un lot d'opérations compensatoires horodatées
#[derive(Clone, Debug)]
pub struct HistoryTransaction {
    pub id: u64,
    pub timestamp: Instant,
    pub wall_time: SystemTime,
    pub description: String,
    pub operations: Vec<UndoOperation>,
    pub draft_before: Option<DraftSnapshot>,
}

pub const MAX_HISTORY_STACK_SIZE: usize = 50;
pub const MAX_DRAFTS_BUFFER_SIZE: usize = 30;

#[derive(Default)]
pub struct ActionHistoryManager {
    pub transactions: Vec<HistoryTransaction>,
    pub redo_transactions: Vec<HistoryTransaction>,
    pub draft_buffer: Vec<DraftSnapshot>,
    pub next_tx_id: u64,
}

impl ActionHistoryManager {
    pub fn push_undo(&mut self, op: UndoOperation) {
        self.push_transaction("Action individuelle", vec![op], None);
    }

    pub fn push_transaction(
        &mut self,
        description: &str,
        operations: Vec<UndoOperation>,
        draft_before: Option<DraftSnapshot>,
    ) {
        self.next_tx_id += 1;
        let tx = HistoryTransaction {
            id: self.next_tx_id,
            timestamp: Instant::now(),
            wall_time: SystemTime::now(),
            description: description.to_string(),
            operations,
            draft_before,
        };
        self.transactions.push(tx);
        if self.transactions.len() > MAX_HISTORY_STACK_SIZE {
            self.transactions.remove(0);
        }
        self.redo_transactions.clear();
    }

    pub fn save_draft(&mut self, window_title: &str, target_hwnd: Option<isize>, text_content: &str) {
        let trimmed = text_content.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(last) = self.draft_buffer.last() {
            if last.text_content == trimmed && last.target_hwnd == target_hwnd {
                return;
            }
        }
        self.draft_buffer.push(DraftSnapshot {
            timestamp: Instant::now(),
            wall_time: SystemTime::now(),
            window_title: window_title.to_string(),
            target_hwnd,
            text_content: trimmed.to_string(),
        });
        if self.draft_buffer.len() > MAX_DRAFTS_BUFFER_SIZE {
            self.draft_buffer.remove(0);
        }
    }

    pub fn get_latest_draft(&self, target_hwnd: Option<isize>) -> Option<DraftSnapshot> {
        if let Some(hwnd) = target_hwnd {
            if let Some(d) = self.draft_buffer.iter().rev().find(|d| d.target_hwnd == Some(hwnd)) {
                return Some(d.clone());
            }
        }
        self.draft_buffer.last().cloned()
    }

    pub fn pop_undo(&mut self) -> Option<UndoOperation> {
        while let Some(mut tx) = self.transactions.pop() {
            if let Some(op) = tx.operations.pop() {
                if !tx.operations.is_empty() {
                    self.transactions.push(tx);
                }
                return Some(op);
            }
        }
        None
    }

    pub fn pop_transaction(&mut self) -> Option<HistoryTransaction> {
        self.transactions.pop()
    }

    pub fn pop_redo_transaction(&mut self) -> Option<HistoryTransaction> {
        self.redo_transactions.pop()
    }

    pub fn transactions_within(&mut self, duration: Duration) -> Vec<HistoryTransaction> {
        let now = Instant::now();
        let mut to_rollback = Vec::new();
        while let Some(last) = self.transactions.last() {
            if now.duration_since(last.timestamp) <= duration {
                to_rollback.push(self.transactions.pop().unwrap());
            } else {
                break;
            }
        }
        to_rollback
    }

    pub fn transactions_by_count(&mut self, count: usize) -> Vec<HistoryTransaction> {
        let mut to_rollback = Vec::new();
        for _ in 0..count {
            if let Some(tx) = self.transactions.pop() {
                to_rollback.push(tx);
            } else {
                break;
            }
        }
        to_rollback
    }

    pub fn pop_redo(&mut self) -> Option<UndoOperation> {
        while let Some(mut tx) = self.redo_transactions.pop() {
            if let Some(op) = tx.operations.pop() {
                if !tx.operations.is_empty() {
                    self.redo_transactions.push(tx);
                }
                return Some(op);
            }
        }
        None
    }

    pub fn clear(&mut self) {
        self.transactions.clear();
        self.redo_transactions.clear();
        self.draft_buffer.clear();
    }
}

pub static ACTION_HISTORY: Mutex<ActionHistoryManager> = Mutex::new(ActionHistoryManager {
    transactions: Vec::new(),
    redo_transactions: Vec::new(),
    draft_buffer: Vec::new(),
    next_tx_id: 0,
});

/// Exécute l'opération d'annulation physique (Undo) et renvoie son inverse pour le Redo
pub fn execute_undo_operation(op: UndoOperation) -> (String, Option<UndoOperation>) {
    match op {
        UndoOperation::CloseWindow(raw_hwnd) => {
            #[cfg(windows)]
            {
                let hwnd = HWND(raw_hwnd as _);
                if !hwnd.0.is_null() && !is_window_hung(hwnd) {
                    unsafe {
                        let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                    ("Fenêtre ouverte fermée.".to_string(), None)
                } else {
                    ("Fenêtre cible déjà fermée ou introuvable.".to_string(), None)
                }
            }
            #[cfg(target_os = "macos")]
            {
                let _ = std::process::Command::new("osascript")
                    .args(["-e", "tell application \"System Events\" to tell (first process whose frontmost is true) to close window 1"])
                    .status();
                ("Fenêtre fermée.".to_string(), None)
            }
            #[cfg(all(not(windows), not(target_os = "macos")))]
            {
                let id_str = format!("0x{:x}", raw_hwnd);
                let _ = std::process::Command::new("wmctrl")
                    .args(["-i", "-c", &id_str])
                    .status()
                    .or_else(|_| {
                        std::process::Command::new("xdotool")
                            .args(["windowclose", &raw_hwnd.to_string()])
                            .status()
                    });
                ("Fenêtre fermée.".to_string(), None)
            }
        }
        UndoOperation::CloseTab { target_hwnd } => {
            #[cfg(windows)]
            if let Some(raw) = target_hwnd {
                let hwnd = HWND(raw as _);
                if !hwnd.0.is_null() && !is_window_hung(hwnd) {
                    force_foreground_window(hwnd);
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            #[cfg(not(windows))]
            let _ = target_hwnd;
            const VK_CONTROL: VIRTUAL_KEY = VIRTUAL_KEY(0x11);
            const VK_W: VIRTUAL_KEY = VIRTUAL_KEY(0x57);
            send_hotkey(&[VK_CONTROL], VK_W);
            ("Onglet ouvert fermé (Ctrl+W).".to_string(), Some(UndoOperation::ReopenTab { target_hwnd }))
        }
        UndoOperation::ReopenTab { target_hwnd } => {
            #[cfg(windows)]
            if let Some(raw) = target_hwnd {
                let hwnd = HWND(raw as _);
                if !hwnd.0.is_null() && !is_window_hung(hwnd) {
                    force_foreground_window(hwnd);
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            #[cfg(not(windows))]
            let _ = target_hwnd;
            const VK_CONTROL: VIRTUAL_KEY = VIRTUAL_KEY(0x11);
            const VK_SHIFT: VIRTUAL_KEY = VIRTUAL_KEY(0x10);
            const VK_T: VIRTUAL_KEY = VIRTUAL_KEY(0x54);
            send_hotkey(&[VK_CONTROL, VK_SHIFT], VK_T);
            ("Onglet rouvert (Ctrl+Shift+T).".to_string(), Some(UndoOperation::CloseTab { target_hwnd }))
        }
        UndoOperation::NavigateBack { target_hwnd } => {
            #[cfg(windows)]
            if let Some(raw) = target_hwnd {
                let hwnd = HWND(raw as _);
                if !hwnd.0.is_null() && !is_window_hung(hwnd) {
                    force_foreground_window(hwnd);
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            #[cfg(not(windows))]
            let _ = target_hwnd;
            const VK_MENU: VIRTUAL_KEY = VIRTUAL_KEY(0x12);
            const VK_LEFT: VIRTUAL_KEY = VIRTUAL_KEY(0x25);
            send_hotkey(&[VK_MENU], VK_LEFT);
            ("Retour arrière dans l'historique du navigateur.".to_string(), Some(UndoOperation::NavigateForward { target_hwnd }))
        }
        UndoOperation::NavigateForward { target_hwnd } => {
            #[cfg(windows)]
            if let Some(raw) = target_hwnd {
                let hwnd = HWND(raw as _);
                if !hwnd.0.is_null() && !is_window_hung(hwnd) {
                    force_foreground_window(hwnd);
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            #[cfg(not(windows))]
            let _ = target_hwnd;
            const VK_MENU: VIRTUAL_KEY = VIRTUAL_KEY(0x12);
            const VK_RIGHT: VIRTUAL_KEY = VIRTUAL_KEY(0x27);
            send_hotkey(&[VK_MENU], VK_RIGHT);
            ("Navigation avant dans l'historique du navigateur.".to_string(), Some(UndoOperation::NavigateBack { target_hwnd }))
        }
        UndoOperation::RevertText { target_hwnd } => {
            #[cfg(windows)]
            if let Some(raw) = target_hwnd {
                let hwnd = HWND(raw as _);
                if !hwnd.0.is_null() && !is_window_hung(hwnd) {
                    force_foreground_window(hwnd);
                    std::thread::sleep(Duration::from_millis(40));
                }
            }
            #[cfg(not(windows))]
            let _ = target_hwnd;
            const VK_CONTROL: VIRTUAL_KEY = VIRTUAL_KEY(0x11);
            const VK_Z: VIRTUAL_KEY = VIRTUAL_KEY(0x5A);
            send_hotkey(&[VK_CONTROL], VK_Z);
            ("Texte annulé (Ctrl+Z).".to_string(), Some(UndoOperation::RedoText { target_hwnd }))
        }
        UndoOperation::RedoText { target_hwnd } => {
            #[cfg(windows)]
            if let Some(raw) = target_hwnd {
                let hwnd = HWND(raw as _);
                if !hwnd.0.is_null() && !is_window_hung(hwnd) {
                    force_foreground_window(hwnd);
                    std::thread::sleep(Duration::from_millis(40));
                }
            }
            #[cfg(not(windows))]
            let _ = target_hwnd;
            const VK_CONTROL: VIRTUAL_KEY = VIRTUAL_KEY(0x11);
            const VK_Y: VIRTUAL_KEY = VIRTUAL_KEY(0x59);
            send_hotkey(&[VK_CONTROL], VK_Y);
            ("Texte rétabli (Ctrl+Y).".to_string(), Some(UndoOperation::RevertText { target_hwnd }))
        }
        UndoOperation::ScrollOpposite { direction, amount, target_hwnd } => {
            let opp_dir = if direction == "down" { "up" } else { "down" };
            let _ = execute_system_actions(&[AgentAction::Scroll {
                direction: opp_dir.to_string(),
                amount: Some(amount),
                window: None,
            }], 0);
            (
                format!("Défilement inverse ({opp_dir}) appliqué."),
                Some(UndoOperation::ScrollOpposite {
                    direction: opp_dir.to_string(),
                    amount,
                    target_hwnd,
                }),
            )
        }
        UndoOperation::CloseFloatingCard(id) => {
            if id == "live_subtitles" {
                crate::floating_window::stop_live_subtitles();
                crate::audio::stop_live_subtitles();
            }
            if let Ok(mut cards) = crate::floating_window::OPEN_FLOATING_CARDS.lock() {
                cards.retain(|c| c.id != id);
            }
            (format!("Carte volante '{id}' fermée."), None)
        }
        UndoOperation::ActivateDictation => {
            IS_DICTATION_ACTIVE.store(true, Ordering::SeqCst);
            ("Mode dictée activé.".to_string(), Some(UndoOperation::DeactivateDictation))
        }
        UndoOperation::DeactivateDictation => {
            IS_DICTATION_ACTIVE.store(false, Ordering::SeqCst);
            ("Mode dictée désactivé.".to_string(), Some(UndoOperation::ActivateDictation))
        }
        UndoOperation::MuteAudio => {
            #[cfg(windows)]
            {
                let _ = crate::ui::duck_other_audio_sessions();
            }
            #[cfg(not(windows))]
            {
                let _ = execute_system_actions(&[AgentAction::MuteAudio], 0);
            }
            ("Audio atténué.".to_string(), Some(UndoOperation::UnmuteAudio))
        }
        UndoOperation::UnmuteAudio => {
            #[cfg(windows)]
            {
                let _ = crate::ui::unduck_other_audio_sessions();
            }
            #[cfg(not(windows))]
            {
                let _ = crate::ui::unduck_other_audio_sessions();
            }
            ("Volume d'origine restauré en fondu.".to_string(), Some(UndoOperation::MuteAudio))
        }
        UndoOperation::CustomPrompt(prompt) => {
            (format!("Annulation via consigne : {prompt}"), None)
        }
    }
}

/// Enregistre un brouillon dans le coffre-fort de sécurité avant modification
pub fn save_draft_snapshot(window_title: &str, target_hwnd: Option<isize>, text_content: &str) {
    if let Ok(mut hist) = ACTION_HISTORY.lock() {
        hist.save_draft(window_title, target_hwnd, text_content);
    }
}

/// Restaure le dernier brouillon sauvegardé
pub fn restore_latest_draft_text(target_hwnd: Option<isize>) -> Option<String> {
    let draft = {
        let hist = ACTION_HISTORY.lock().ok()?;
        hist.get_latest_draft(target_hwnd)?
    };
    Some(draft.text_content)
}

/// Réinitialise l'ensemble des piles Undo et Redo
pub fn clear_action_history() {
    if let Ok(mut hist) = ACTION_HISTORY.lock() {
        hist.clear();
    }
}

/// Annule la dernière transaction système enregistrée et empile son inverse sur le Redo
pub fn undo_last_system_action() -> Option<String> {
    let tx = {
        let mut hist = ACTION_HISTORY.lock().ok()?;
        hist.pop_transaction()?
    };

    let mut inverse_ops = Vec::new();
    let mut feedbacks = Vec::new();

    for op in tx.operations.into_iter().rev() {
        let (msg, inv) = execute_undo_operation(op);
        feedbacks.push(msg);
        if let Some(i) = inv {
            inverse_ops.push(i);
        }
    }

    if !inverse_ops.is_empty() {
        if let Ok(mut hist) = ACTION_HISTORY.lock() {
            let inv_tx = HistoryTransaction {
                id: tx.id,
                timestamp: Instant::now(),
                wall_time: SystemTime::now(),
                description: format!("Rétablissement : {}", tx.description),
                operations: inverse_ops,
                draft_before: tx.draft_before,
            };
            hist.redo_transactions.push(inv_tx);
        }
    }

    Some(if feedbacks.is_empty() {
        "Dernière action annulée.".to_string()
    } else {
        feedbacks.join(" ")
    })
}

/// Annule l'ensemble des actions exécutées dans un créneau temporel donné
pub fn undo_time_window(minutes: Option<u32>, count: Option<usize>) -> String {
    let mut hist = match ACTION_HISTORY.lock() {
        Ok(g) => g,
        Err(_) => return "Historique temporairement indisponible.".to_string(),
    };

    let transactions = if let Some(m) = minutes {
        hist.transactions_within(Duration::from_secs((m as u64).max(1) * 60))
    } else if let Some(c) = count {
        hist.transactions_by_count(c.max(1))
    } else {
        hist.transactions_within(Duration::from_secs(300))
    };
    drop(hist);

    if transactions.is_empty() {
        return "Aucune action récente enregistrée dans ce créneau.".to_string();
    }

    let total_tx = transactions.len();
    let mut undone_ops = 0;
    for tx in transactions {
        for op in tx.operations.into_iter().rev() {
            let _ = execute_undo_operation(op);
            undone_ops += 1;
        }
    }
    format!("{total_tx} transaction(s) et {undone_ops} action(s) annulée(s). L'état antérieur a été rétabli.")
}

/// Rétablit la dernière action annulée et empile son inverse sur le Undo
pub fn redo_last_system_action() -> Option<String> {
    let tx = {
        let mut hist = ACTION_HISTORY.lock().ok()?;
        hist.pop_redo_transaction()?
    };

    let mut inverse_ops = Vec::new();
    let mut feedbacks = Vec::new();

    for op in tx.operations.into_iter().rev() {
        let (msg, inv) = execute_undo_operation(op);
        feedbacks.push(msg);
        if let Some(i) = inv {
            inverse_ops.push(i);
        }
    }

    if !inverse_ops.is_empty() {
        if let Ok(mut hist) = ACTION_HISTORY.lock() {
            let redo_tx = HistoryTransaction {
                id: tx.id,
                timestamp: Instant::now(),
                wall_time: SystemTime::now(),
                description: tx.description,
                operations: inverse_ops,
                draft_before: tx.draft_before,
            };
            hist.transactions.push(redo_tx);
        }
    }

    Some(if feedbacks.is_empty() {
        "Action rétablie.".to_string()
    } else {
        feedbacks.join(" ")
    })
}