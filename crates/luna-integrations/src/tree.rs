//! Lo que hay en un comprimido, puesto en árbol (PRV-32…35).

use crate::archive::Listing;
use luna_core::collate::{sort_key, SortKey};
use luna_core::i18n::is_spanish;
use std::cmp::Ordering;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Order {
    #[default]
    Name,
    Size,
    Date,
}

#[derive(Debug, Clone)]
pub struct Node {
    pub name: String,
    /// Su ruta dentro del comprimido.
    pub path: String,
    /// Lo que ocupa sin comprimir (una carpeta, todo lo suyo); −1 si no se sabe.
    pub size: i64,
    /// Segundos Unix; 0 si no se sabe.
    pub mtime: i64,
    pub is_dir: bool,
    pub encrypted: bool,
    /// La carpeta enseña lo que tiene dentro.
    pub open: bool,
    kids: Vec<usize>,
    parent: usize,
    key: SortKey,
}

/// El primero es el propio comprimido, y cada carpeta va antes que lo suyo.
pub struct Tree {
    nodes: Vec<Node>,
    pub files: usize,
    pub dirs: usize,
    pub size: i64,
    pub encrypted: bool,
    pub truncated: bool,
}

/// Cuántas carpetas, unas dentro de otras, se enseñan: con más, solo un archivo hecho para
/// molestar. Lo que quede por debajo va en el nombre.
const DEEPEST: usize = 200;

impl Tree {
    pub fn new(list: Listing) -> Tree {
        let mut t = Tree { nodes: vec![node("", "", true, 0)], files: 0, dirs: 0, size: 0, encrypted: false, truncated: list.truncated };
        let mut dirs: HashMap<String, usize> = HashMap::from([(String::new(), 0)]);
        for e in list.entries {
            if e.is_dir {
                let end = e.path.match_indices('/').nth(DEEPEST).map_or(e.path.len(), |m| m.0);
                let i = t.folder(&mut dirs, &e.path[..end]);
                t.nodes[i].mtime = e.mtime;
                continue;
            }
            let last = e.path.match_indices('/').take(DEEPEST).last();
            let (dir, name) = last.map_or(("", e.path.as_str()), |m| (&e.path[..m.0], &e.path[m.0 + 1..]));
            let parent = t.folder(&mut dirs, dir);
            let i = t.add(node(name, &e.path, false, parent));
            let n = &mut t.nodes[i];
            (n.size, n.mtime, n.encrypted) = (e.size, e.mtime, e.encrypted);
            t.encrypted |= e.encrypted;
            t.files += 1;
        }
        t.dirs = dirs.len() - 1;
        // De dentro afuera: lo de una carpeta va siempre después que ella.
        for i in (1..t.nodes.len()).rev() {
            let (parent, size) = (t.nodes[i].parent, t.nodes[i].size.max(0));
            t.nodes[parent].size += size;
        }
        t.size = t.nodes[0].size;
        t.sort(Order::Name, false);
        if let [only] = t.nodes[0].kids[..] {
            t.nodes[only].open = true;
        }
        t
    }

    fn add(&mut self, n: Node) -> usize {
        let (i, parent) = (self.nodes.len(), n.parent);
        self.nodes.push(n);
        self.nodes[parent].kids.push(i);
        i
    }

    /// La carpeta `path`, que se crea con las suyas si hace falta: muchos no las apuntan.
    fn folder(&mut self, dirs: &mut HashMap<String, usize>, path: &str) -> usize {
        // Hasta dónde está hecho ya.
        let mut known = path.len();
        while !dirs.contains_key(&path[..known]) {
            known = path[..known].rfind('/').unwrap_or(0);
        }
        let mut at = dirs[&path[..known]];
        while known < path.len() {
            let start = if known == 0 { 0 } else { known + 1 };
            let end = path[start..].find('/').map_or(path.len(), |i| start + i);
            at = self.add(node(&path[start..end], &path[..end], true, at));
            dirs.insert(path[..end].into(), at);
            known = end;
        }
        at
    }

    /// Las carpetas van siempre primero.
    pub fn sort(&mut self, by: Order, down: bool) {
        for i in 0..self.nodes.len() {
            let mut kids = std::mem::take(&mut self.nodes[i].kids);
            kids.sort_by(|a, b| {
                let (a, b) = (&self.nodes[*a], &self.nodes[*b]);
                let order = match by {
                    Order::Name => Ordering::Equal,
                    Order::Size => a.size.cmp(&b.size),
                    Order::Date => a.mtime.cmp(&b.mtime),
                }
                .then_with(|| a.key.cmp(&b.key));
                b.is_dir.cmp(&a.is_dir).then(if down { order.reverse() } else { order })
            });
            self.nodes[i].kids = kids;
        }
    }

    /// Las filas que se ven, de arriba abajo: cuál es cada una y a qué nivel está.
    pub fn rows(&self) -> Vec<(usize, usize)> {
        let (mut out, mut todo) = (Vec::new(), vec![(0, 0)]);
        while let Some((i, level)) = todo.pop() {
            if i > 0 {
                out.push((i, level - 1));
            }
            if i == 0 || self.nodes[i].open {
                todo.extend(self.nodes[i].kids.iter().rev().map(|k| (*k, level + 1)));
            }
        }
        out
    }

    pub fn node(&self, i: usize) -> &Node {
        &self.nodes[i]
    }

    pub fn toggle(&mut self, i: usize) {
        self.nodes[i].open ^= true;
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.len() == 1
    }
}

fn node(name: &str, path: &str, is_dir: bool, parent: usize) -> Node {
    Node { name: name.into(), path: path.into(), size: 0, mtime: 0, is_dir, encrypted: false, open: false, kids: Vec::new(), parent, key: sort_key(name, is_spanish()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::ArchiveEntry;

    fn entry(path: &str, size: i64, mtime: i64) -> ArchiveEntry {
        ArchiveEntry { path: path.into(), size, is_dir: size < -1, mtime, encrypted: path.contains("secreto") }
    }

    fn shown(t: &Tree) -> Vec<String> {
        t.rows().into_iter().map(|(i, level)| format!("{}{} {}", "  ".repeat(level), t.node(i).name, t.node(i).size)).collect()
    }

    /// Las carpetas que no dice se crean; suman lo suyo; y si solo hay una, está abierta.
    #[test]
    fn un_arbol() {
        let list = |e: Vec<ArchiveEntry>| Listing { entries: e, truncated: false };
        let mut t = Tree::new(list(vec![
            entry("proyecto/b.txt", 30, 5), entry("proyecto/sub/hondo/c.txt", 100, 9), entry("proyecto/a.txt", 50, 7),
            entry("proyecto/vacía", -2, 3), entry("proyecto/sub/secreto.txt", 1, 1),
        ]));
        assert_eq!((t.files, t.dirs, t.size, t.encrypted), (4, 4, 181, true));
        assert_eq!(shown(&t), ["proyecto 181", "  sub 101", "  vacía 0", "  a.txt 50", "  b.txt 30"]);
        let sub = t.rows()[1].0;
        assert_eq!(t.node(sub).path, "proyecto/sub");
        t.toggle(sub);
        assert_eq!(shown(&t)[1..4], ["  sub 101", "    hondo 100", "    secreto.txt 1"]);
        t.toggle(sub);
        t.sort(Order::Size, false);
        assert_eq!(shown(&t)[1..], ["  vacía 0", "  sub 101", "  b.txt 30", "  a.txt 50"]);
        // Al revés, las carpetas siguen delante.
        t.sort(Order::Date, true);
        assert_eq!(shown(&t)[1..], ["  vacía 0", "  sub 101", "  a.txt 50", "  b.txt 30"]);

        let t = Tree::new(list(vec![entry("uno.txt", 1, 0), entry("dos/x", 2, 0)]));
        assert_eq!(shown(&t), ["dos 2", "uno.txt 1"]);
        assert!(Tree::new(list(vec![])).is_empty());
    }

    /// Muchas carpetas, unas dentro de otras, no lo tumban.
    #[test]
    fn muy_hondo() {
        let path = "a/".repeat(20_000) + "x";
        let mut t = Tree::new(Listing { entries: vec![entry(&path, 7, 0)], truncated: true });
        assert_eq!((t.dirs, t.size, t.truncated), (DEEPEST, 7, true));
        while let Some(i) = t.rows().last().map(|r| r.0).filter(|i| t.node(*i).is_dir && !t.node(*i).open) {
            t.toggle(i);
        }
        assert_eq!((t.rows().len(), t.node(t.rows()[DEEPEST].0).size), (DEEPEST + 1, 7));
    }
}
