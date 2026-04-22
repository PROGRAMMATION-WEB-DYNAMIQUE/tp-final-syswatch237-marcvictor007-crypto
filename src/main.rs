// ============================================================
//  SysWatch — Moniteur Système en Réseau
//  TP Intégral Rust | Génie Logiciel L4 | 2025-2026
//  Toutes les étapes : 1 → 5 (Bonus inclus)
// ============================================================

use std::fmt;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::fs::OpenOptions;

use sysinfo::System;

// ============================================================
//  ÉTAPE 1 — Modélisation des données
// ============================================================

#[derive(Debug, Clone)]
struct CpuInfo {
    usage_percent: f32,
    core_count: usize,
}

impl fmt::Display for CpuInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let bar = make_bar(self.usage_percent, 20);
        write!(
            f,
            "CPU  [{bar}] {:.1}%  ({} cœurs)",
            self.usage_percent, self.core_count
        )
    }
}

#[derive(Debug, Clone)]
struct MemInfo {
    total_mb: u64,
    used_mb: u64,
    free_mb: u64,
}

impl fmt::Display for MemInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let pct = if self.total_mb > 0 {
            self.used_mb as f32 / self.total_mb as f32 * 100.0
        } else {
            0.0
        };
        let bar = make_bar(pct, 20);
        write!(
            f,
            "RAM  [{bar}] {:.1}%  ({} Mo / {} Mo  —  libre : {} Mo)",
            pct, self.used_mb, self.total_mb, self.free_mb
        )
    }
}

#[derive(Debug, Clone)]
struct ProcessInfo {
    pid: u32,
    name: String,
    cpu_percent: f32,
    mem_mb: u64,
}

impl fmt::Display for ProcessInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "  {:>6}  {:<25}  CPU {:>5.1}%  MEM {:>6} Mo",
            self.pid, self.name, self.cpu_percent, self.mem_mb
        )
    }
}

#[derive(Debug, Clone)]
struct SystemSnapshot {
    timestamp: String,
    cpu: CpuInfo,
    mem: MemInfo,
    processes: Vec<ProcessInfo>,
}

impl fmt::Display for SystemSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "╔══════════════════════════════════════════════╗")?;
        writeln!(f, "║         SysWatch — Snapshot Système           ║")?;
        writeln!(f, "║  Horodatage : {:<31}║", self.timestamp)?;
        writeln!(f, "╠══════════════════════════════════════════════╣")?;
        writeln!(f, "║ {:<45}║", self.cpu)?;
        writeln!(f, "║ {:<45}║", self.mem)?;
        writeln!(f, "╠══════════════════════════════════════════════╣")?;
        writeln!(f, "║  TOP 5 PROCESSUS (par CPU)                    ║")?;
        writeln!(f, "║  {:>6}  {:<25}  {:>8}  {:>9}  ║", "PID", "NOM", "CPU", "MEM")?;
        writeln!(f, "║  {:<45}║", "─".repeat(45))?;
        for p in &self.processes {
            writeln!(f, "║{}║", p)?;
        }
        write!(f, "╚══════════════════════════════════════════════╝")
    }
}

// ============================================================
//  Utilitaire : barre ASCII proportionnelle
// ============================================================

fn make_bar(percent: f32, width: usize) -> String {
    let filled = ((percent / 100.0) * width as f32).round() as usize;
    let filled = filled.min(width);
    let empty = width - filled;
    format!("{}{}", "█".repeat(filled), "░".repeat(empty))
}

// ============================================================
//  ÉTAPE 2 — Collecte réelle et gestion d'erreurs
// ============================================================

#[derive(Debug)]
enum SysWatchError {
    CollectError(String),
    IoError(std::io::Error),
}

impl fmt::Display for SysWatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SysWatchError::CollectError(msg) => write!(f, "Erreur de collecte : {}", msg),
            SysWatchError::IoError(e) => write!(f, "Erreur I/O : {}", e),
        }
    }
}

impl From<std::io::Error> for SysWatchError {
    fn from(e: std::io::Error) -> Self {
        SysWatchError::IoError(e)
    }
}

fn timestamp_now() -> String {
    // Horodatage simple sans chrono pour la compatibilité
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let h = (secs % 86400) / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    // Juste heure UTC pour simplifier ; en prod on utiliserait chrono
    format!("UTC {:02}:{:02}:{:02}", h, m, s)
}

fn collect_snapshot() -> Result<SystemSnapshot, SysWatchError> {
    let mut sys = System::new_all();
    // Première passe — nécessaire pour avoir des valeurs CPU correctes
    sys.refresh_all();
    thread::sleep(Duration::from_millis(200));
    sys.refresh_all();

    // CPU global
    let cpu_usage = sys.global_cpu_info().cpu_usage();
    let core_count = sys.cpus().len();

    let cpu = CpuInfo {
        usage_percent: cpu_usage,
        core_count,
    };

    // Mémoire (sysinfo donne des valeurs en octets)
    let total_mb = sys.total_memory() / 1024 / 1024;
    let used_mb = sys.used_memory() / 1024 / 1024;
    let free_mb = sys.free_memory() / 1024 / 1024;

    if total_mb == 0 {
        return Err(SysWatchError::CollectError(
            "Impossible de lire la mémoire totale".to_string(),
        ));
    }

    let mem = MemInfo {
        total_mb,
        used_mb,
        free_mb,
    };

    // Processus — top 5 CPU
    let mut processes: Vec<ProcessInfo> = sys
        .processes()
        .iter()
        .map(|(pid, proc)| ProcessInfo {
            pid: pid.as_u32(),
            name: proc.name().to_string(),
            cpu_percent: proc.cpu_usage(),
            mem_mb: proc.memory() / 1024 / 1024,
        })
        .collect();

    // Tri décroissant par CPU
    processes.sort_by(|a, b| {
        b.cpu_percent
            .partial_cmp(&a.cpu_percent)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let processes = processes.into_iter().take(5).collect();

    Ok(SystemSnapshot {
        timestamp: timestamp_now(),
        cpu,
        mem,
        processes,
    })
}

// ============================================================
//  ÉTAPE 3 — Formatage des réponses réseau
// ============================================================

fn format_response(snapshot: &SystemSnapshot, command: &str) -> String {
    match command.trim().to_lowercase().as_str() {
        "cpu" => {
            format!(
                "\n=== CPU ===\n{}\nHorodatage : {}\n",
                snapshot.cpu, snapshot.timestamp
            )
        }

        "mem" => {
            format!(
                "\n=== MÉMOIRE ===\n{}\nHorodatage : {}\n",
                snapshot.mem, snapshot.timestamp
            )
        }

        "ps" => {
            let mut out = format!(
                "\n=== TOP 5 PROCESSUS ===\n  {:>6}  {:<25}  {:>8}  {:>9}\n",
                "PID", "NOM", "CPU", "MEM (Mo)"
            );
            out.push_str(&format!("  {}\n", "─".repeat(55)));
            for p in &snapshot.processes {
                out.push_str(&format!("{}\n", p));
            }
            out.push_str(&format!("Horodatage : {}\n", snapshot.timestamp));
            out
        }

        "all" => {
            format!("\n{}\n", snapshot)
        }

        "help" => {
            "\n=== COMMANDES DISPONIBLES ===\n\
              cpu   — Utilisation du processeur\n\
              mem   — État de la mémoire RAM\n\
              ps    — Top 5 processus (par CPU)\n\
              all   — Snapshot complet\n\
              help  — Cette aide\n\
              quit  — Déconnecter le client\n\n"
                .to_string()
        }

        "quit" => "__QUIT__".to_string(),

        other => {
            format!(
                "\nCommande inconnue : '{}'\nTape 'help' pour voir les commandes disponibles.\n\n",
                other
            )
        }
    }
}

// ============================================================
//  ÉTAPE 5 — Journalisation fichier (Bonus)
// ============================================================

fn log_event(message: &str) {
    let ts = timestamp_now();
    let line = format!("[{}] {}\n", ts, message);

    // On ignore silencieusement les erreurs d'écriture de log
    // pour ne pas planter le serveur
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open("syswatch.log")
    {
        let _ = file.write_all(line.as_bytes());
    }
}

// ============================================================
//  ÉTAPE 4 — Serveur TCP multi-threadé
// ============================================================

fn handle_client(
    stream: TcpStream,
    snapshot_arc: Arc<Mutex<SystemSnapshot>>,
    addr: String,
) {
    log_event(&format!("CONNEXION  {}", addr));

    let mut writer = match stream.try_clone() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Impossible de cloner le stream : {}", e);
            return;
        }
    };

    let reader = BufReader::new(stream);

    // Message de bienvenue
    let welcome = "\n╔══════════════════════════════╗\n\
                     ║   Bienvenue sur SysWatch 🖥️  ║\n\
                     ╚══════════════════════════════╝\n\
                     Tape 'help' pour les commandes.\n> ";
    let _ = writer.write_all(welcome.as_bytes());

    for line in reader.lines() {
        let command = match line {
            Ok(l) => l,
            Err(_) => break,
        };

        let command = command.trim().to_string();
        if command.is_empty() {
            let _ = writer.write_all(b"> ");
            continue;
        }

        log_event(&format!("COMMANDE   {}  =>  {}", addr, command));

        // Lecture du snapshot partagé (sous verrou)
        let snapshot = {
            let lock = snapshot_arc.lock().unwrap();
            lock.clone()
        };

        let response = format_response(&snapshot, &command);

        if response == "__QUIT__" {
            let _ = writer.write_all(b"\nAu revoir !\n");
            log_event(&format!("DECONNEXION {}", addr));
            break;
        }

        let _ = writer.write_all(response.as_bytes());
        let _ = writer.write_all(b"\n> ");
    }
}

fn main() {
    println!("╔════════════════════════════════════════╗");
    println!("║     SysWatch — Démarrage du serveur    ║");
    println!("╚════════════════════════════════════════╝");

    // Collecte initiale
    let initial_snapshot = match collect_snapshot() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Erreur initiale : {}", e);
            std::process::exit(1);
        }
    };

    // Snapshot partagé entre tous les threads
    let snapshot_arc: Arc<Mutex<SystemSnapshot>> =
        Arc::new(Mutex::new(initial_snapshot));

    // Thread de rafraîchissement toutes les 5 secondes
    {
        let arc_clone = Arc::clone(&snapshot_arc);
        thread::spawn(move || loop {
            thread::sleep(Duration::from_secs(5));
            match collect_snapshot() {
                Ok(new_snap) => {
                    let mut lock = arc_clone.lock().unwrap();
                    *lock = new_snap;
                    println!("[Refresh] Snapshot mis à jour.");
                }
                Err(e) => {
                    eprintln!("[Refresh] Erreur : {}", e);
                }
            }
        });
    }

    let addr = "127.0.0.1:7878";
    let listener = TcpListener::bind(addr).expect("Impossible de lier le port 7878");

    println!("Serveur TCP en écoute sur {}  (Ctrl+C pour quitter)", addr);
    println!("Connecte-toi avec :  telnet 127.0.0.1 7878");
    println!("                ou : nc 127.0.0.1 7878\n");
    log_event("SERVEUR DÉMARRÉ sur 127.0.0.1:7878");

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let addr = stream
                    .peer_addr()
                    .map(|a| a.to_string())
                    .unwrap_or_else(|_| "inconnu".to_string());

                println!("[+] Nouveau client connecté : {}", addr);

                let arc_clone = Arc::clone(&snapshot_arc);
                thread::spawn(move || {
                    handle_client(stream, arc_clone, addr);
                });
            }
            Err(e) => {
                eprintln!("Erreur de connexion entrante : {}", e);
            }
        }
    }
}
