//! Deshacer y rehacer (UND-01…10).
//!
//! Cada paso guarda pares exactos `antes → después`. Deshacer nunca elimina datos
//! definitivamente: lo creado va a la papelera (UND-04). Deshacer y rehacer se ejecutan
//! como trabajos normales; al terminar, sus pares reales forman el paso contrario (UND-05).

use crate::i18n::{tr, trf};
use crate::ops::{JobKind, JobResult, JobSpec};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoKind {
    Copy,
    Move,
    Link,
    Trash,
    Restore,
    Rename,
    Create,
}

#[derive(Debug, Clone)]
pub struct UndoStep {
    pub kind: UndoKind,
    pub pairs: Vec<(PathBuf, PathBuf)>,
    /// En «crear»: si cada elemento es carpeta.
    pub dirs: Vec<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Undo,
    Redo,
}

#[derive(Default)]
pub struct UndoStack {
    undo: Vec<UndoStep>,
    redo: Vec<UndoStep>,
    /// Paso en marcha (UND-07).
    running: Option<(Direction, UndoStep)>,
}

const MAX: usize = 100;

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned())
}

impl UndoStep {
    /// Paso a partir de un trabajo terminado (UND-02). `None` si no se registra.
    pub fn from_job(r: &JobResult) -> Option<UndoStep> {
        if r.spec.from_undo || r.pairs.is_empty() {
            return None;
        }
        let kind = match &r.spec.kind {
            JobKind::Copy(_) | JobKind::CopyExact(_) => UndoKind::Copy,
            JobKind::Move(_) | JobKind::MoveExact(_) => UndoKind::Move,
            JobKind::Link(_) => UndoKind::Link,
            JobKind::Trash => UndoKind::Trash,
            JobKind::RestoreRecycled | JobKind::RestoreOriginal => UndoKind::Restore,
            JobKind::Rename(_) => UndoKind::Rename,
            _ => return None,
        };
        Some(UndoStep { kind, pairs: r.pairs.clone(), dirs: Vec::new() })
    }

    /// Descripción para el menú (UND-09): «copiar «x»», «mover 3 elementos»…
    pub fn describe(&self) -> String {
        let what = if self.pairs.len() == 1 {
            let (a, b) = &self.pairs[0];
            let p = match self.kind {
                UndoKind::Link | UndoKind::Restore | UndoKind::Create => b,
                _ => a,
            };
            format!("«{}»", name_of(p))
        } else {
            trf("%1 elementos", &[&self.pairs.len().to_string()])
        };
        let verb = match self.kind {
            UndoKind::Copy => "copiar %1",
            UndoKind::Move => "mover %1",
            UndoKind::Link => "crear enlace a %1",
            UndoKind::Trash => "mover a la papelera %1",
            UndoKind::Restore => "restaurar %1",
            UndoKind::Rename => "renombrar %1",
            UndoKind::Create => "crear %1",
        };
        trf(verb, &[&what])
    }

    /// El trabajo que deshace o rehace este paso.
    pub fn job(&self, dir: Direction) -> JobSpec {
        let firsts: Vec<PathBuf> = self.pairs.iter().map(|p| p.0.clone()).collect();
        let seconds: Vec<PathBuf> = self.pairs.iter().map(|p| p.1.clone()).collect();
        let kind_sources = match (self.kind, dir) {
            (UndoKind::Copy, Direction::Undo) => (JobKind::Trash, seconds),
            (UndoKind::Copy, Direction::Redo) => (JobKind::CopyExact(seconds), firsts),
            (UndoKind::Move, Direction::Undo) => (JobKind::MoveExact(firsts), seconds),
            (UndoKind::Move, Direction::Redo) => (JobKind::MoveExact(seconds), firsts),
            (UndoKind::Link, Direction::Undo) => (JobKind::Unlink, seconds),
            (UndoKind::Link, Direction::Redo) => {
                // Recrear cada enlace en su carpeta: un trabajo de enlace por carpeta común.
                let dir = seconds.first().and_then(|p| p.parent()).map(|p| p.to_path_buf()).unwrap_or_default();
                (JobKind::Link(dir), firsts)
            }
            (UndoKind::Trash, Direction::Undo) => (JobKind::RestoreOriginal, firsts),
            (UndoKind::Trash, Direction::Redo) => (JobKind::Trash, firsts),
            (UndoKind::Restore, Direction::Undo) => (JobKind::Trash, seconds),
            (UndoKind::Restore, Direction::Redo) => (JobKind::RestoreOriginal, firsts),
            (UndoKind::Rename, Direction::Undo) => (JobKind::Rename(firsts), seconds),
            (UndoKind::Rename, Direction::Redo) => (JobKind::Rename(seconds), firsts),
            (UndoKind::Create, Direction::Undo) => (JobKind::Trash, seconds),
            (UndoKind::Create, Direction::Redo) => (JobKind::Create(self.dirs.clone()), seconds),
        };
        let mut spec = JobSpec::new(kind_sources.0, kind_sources.1);
        spec.from_undo = true;
        spec
    }

    /// Con el resultado real del trabajo, el paso para la otra pila (UND-05).
    fn after(&self, dir: Direction, r: &JobResult) -> Option<UndoStep> {
        if r.pairs.is_empty() {
            return None;
        }
        let pairs: Vec<(PathBuf, PathBuf)> = match (self.kind, dir) {
            // Lo que el trabajo devuelve ya va en el sentido del paso original…
            (UndoKind::Copy, Direction::Redo) | (UndoKind::Rename, Direction::Redo) | (UndoKind::Link, Direction::Redo) => r.pairs.clone(),
            (UndoKind::Move, Direction::Redo) | (UndoKind::Restore, Direction::Redo) => r.pairs.clone(),
            (UndoKind::Trash, Direction::Redo) => r.pairs.clone(),
            // …o al revés (deshacer devuelve después → antes).
            (UndoKind::Move, Direction::Undo) | (UndoKind::Rename, Direction::Undo) => r.pairs.iter().map(|(a, b)| (b.clone(), a.clone())).collect(),
            // Restaurado (quizá con otro nombre): rehacer lo manda otra vez a la papelera.
            (UndoKind::Trash, Direction::Undo) => r.pairs.iter().map(|(_, restored)| (restored.clone(), restored.clone())).collect(),
            (UndoKind::Copy, Direction::Undo) | (UndoKind::Restore, Direction::Undo) | (UndoKind::Create, Direction::Undo) | (UndoKind::Link, Direction::Undo) => {
                // Solo lo que salió bien.
                let done: Vec<PathBuf> = r.pairs.iter().map(|p| if p.1.as_os_str().is_empty() { p.0.clone() } else { p.1.clone() }).collect();
                self.pairs.iter().filter(|(_, b)| done.iter().any(|d| d == b)).cloned().collect()
            }
            (UndoKind::Create, Direction::Redo) => r.pairs.clone(),
        };
        if pairs.is_empty() {
            return None;
        }
        let dirs = if self.kind == UndoKind::Create { pairs.iter().map(|(_, b)| self.dir_of(b)).collect() } else { Vec::new() };
        Some(UndoStep { kind: self.kind, pairs, dirs })
    }

    fn dir_of(&self, p: &Path) -> bool {
        self.pairs.iter().position(|(_, b)| b == p).and_then(|i| self.dirs.get(i).copied()).unwrap_or(false)
    }
}

impl UndoStack {
    /// Registra un paso; vacía rehacer (UND-02).
    pub fn push(&mut self, step: UndoStep) {
        if step.pairs.is_empty() {
            return;
        }
        self.undo.push(step);
        if self.undo.len() > MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn push_job(&mut self, r: &JobResult) {
        if let Some(s) = UndoStep::from_job(r) {
            self.push(s);
        }
    }

    pub fn busy(&self) -> bool {
        self.running.is_some()
    }

    pub fn can_undo(&self) -> bool {
        !self.busy() && !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.busy() && !self.redo.is_empty()
    }

    /// Texto del menú (UND-09).
    pub fn label(&self, dir: Direction) -> String {
        let (base, step) = match dir {
            Direction::Undo => (tr("Deshacer"), self.undo.last()),
            Direction::Redo => (tr("Rehacer"), self.redo.last()),
        };
        match step {
            Some(s) => format!("{base} {}", s.describe()),
            None => base,
        }
    }

    /// Saca el paso y devuelve el trabajo a lanzar.
    pub fn begin(&mut self, dir: Direction) -> Option<JobSpec> {
        if self.busy() {
            return None;
        }
        let step = match dir {
            Direction::Undo => self.undo.pop()?,
            Direction::Redo => self.redo.pop()?,
        };
        let job = step.job(dir);
        self.running = Some((dir, step));
        Some(job)
    }

    /// Termina el paso en marcha con el resultado del trabajo. Devuelve el texto de estado (UND-10).
    pub fn finish(&mut self, r: &JobResult) -> Option<String> {
        if !r.spec.from_undo {
            return None;
        }
        let (dir, step) = self.running.take()?;
        if let Some(next) = step.after(dir, r) {
            match dir {
                Direction::Undo => self.redo.push(next),
                Direction::Redo => self.undo.push(next),
            }
        }
        let base = match dir {
            Direction::Undo => tr("Deshecho: "),
            Direction::Redo => tr("Rehecho: "),
        };
        let mut msg = format!("{base}{}", step.describe());
        if let Some(e) = r.errors.iter().find(|e| **e != tr("Cancelado.")) {
            msg.push_str(&trf(" (con errores: %1)", &[e]));
        }
        Some(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{run_blocking, Answer};

    #[test]
    fn und_mover_deshacer_rehacer() {
        crate::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("f"), "x").unwrap();
        let mut st = UndoStack::default();
        let r = run_blocking(JobSpec::new(JobKind::Move(b.clone()), vec![a.join("f")]), Answer::Cancel);
        st.push_job(&r);
        assert!(b.join("f").exists());
        assert_eq!(st.label(Direction::Undo), "Deshacer mover «f»");

        let job = st.begin(Direction::Undo).unwrap();
        assert!(!st.can_undo());
        let r = run_blocking(job, Answer::Cancel);
        assert_eq!(st.finish(&r).unwrap(), "Deshecho: mover «f»");
        assert!(a.join("f").exists() && !b.join("f").exists());

        let job = st.begin(Direction::Redo).unwrap();
        let r = run_blocking(job, Answer::Cancel);
        st.finish(&r);
        assert!(b.join("f").exists() && !a.join("f").exists());
        assert!(st.can_undo());
    }

    #[test]
    fn und_renombrar_lote() {
        crate::i18n::init("es");
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("uno"), d.path().join("dos"));
        std::fs::write(&a, "1").unwrap();
        let mut st = UndoStack::default();
        let r = run_blocking(JobSpec::new(JobKind::Rename(vec![b.clone()]), vec![a.clone()]), Answer::Cancel);
        st.push_job(&r);
        let r = run_blocking(st.begin(Direction::Undo).unwrap(), Answer::Cancel);
        st.finish(&r);
        assert!(a.exists() && !b.exists());
        let r = run_blocking(st.begin(Direction::Redo).unwrap(), Answer::Cancel);
        st.finish(&r);
        assert!(b.exists() && !a.exists());
    }

    #[test]
    fn und_02_no_se_registra_desde_deshacer() {
        let mut spec = JobSpec::new(JobKind::Delete, vec![]);
        spec.from_undo = true;
        let r = JobResult { id: 0, spec, errors: vec![], pairs: vec![(PathBuf::from("a"), PathBuf::from("b"))], cancelled: false, denied: vec![], denied_errors: 0 };
        assert!(UndoStep::from_job(&r).is_none());
    }
}
