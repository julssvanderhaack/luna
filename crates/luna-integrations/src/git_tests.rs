//! Repositorios con trampas: cada cosa que git ejecutaría por su cuenta deja una señal, y mirar
//! el repositorio desde Luna no puede dejar ninguna. Se comprueba también que las trampas
//! funcionan, con git a secas. Y «Descartar cambios», que no borra lo que nunca se confirmó.

use super::tests::isolate;
use super::*;
use std::collections::BTreeSet;

struct Trap {
    tmp: tempfile::TempDir,
    trust: Trust,
}

impl Trap {
    /// Un repositorio con un archivo confirmado.
    fn new() -> Option<Trap> {
        if !available() {
            eprintln!("git no está: se salta");
            return None;
        }
        isolate();
        let t = Trap { tmp: tempfile::tempdir().unwrap(), trust: Trust::default() };
        std::fs::create_dir_all(t.tmp.path().join("señales")).unwrap();
        std::fs::create_dir_all(t.root()).unwrap();
        t.git(&["init", "-q", "-b", "main"]);
        t.write("a.txt", "uno\n");
        t.git(&["add", "-A"]);
        t.git(&["commit", "-q", "-m", "primero"]);
        Some(t)
    }

    fn root(&self) -> PathBuf {
        self.tmp.path().join("repo")
    }

    fn repo(&self) -> Repo {
        self.trust.repo(&self.root())
    }

    fn write(&self, name: &str, text: &str) {
        let p = self.root().join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn read(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.root().join(name)).ok().map(|t| t.trim().to_string())
    }

    /// Git a secas, como en una consola.
    fn plain(&self, dir: &Path, args: &[&str]) -> exec::Captured {
        let mut c = exec::command(git_exe().unwrap(), false);
        c.arg("-C").arg(dir).args(args);
        exec::capture(c, None, Some(Duration::from_secs(60)), None).unwrap()
    }

    fn git(&self, args: &[&str]) {
        let o = self.plain(&self.root(), args);
        assert!(o.ok(), "git {args:?}: {}", o.stderr_text());
    }

    /// Una orden que deja la señal `name` y luego hace `then`.
    fn mark(&self, name: &str, then: &str) -> String {
        let to = self.tmp.path().join("señales").join(name).to_string_lossy().replace('\\', "/");
        format!("echo x >> '{to}'; {then}")
    }

    /// Las señales que hay; y las quita.
    fn marks(&self) -> BTreeSet<String> {
        let d = self.tmp.path().join("señales");
        let seen: BTreeSet<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        for s in &seen {
            std::fs::remove_file(d.join(s)).unwrap();
        }
        seen
    }

    fn run(&self, args: &[&str], rels: &[&str]) -> Result<String, String> {
        let trust = Trust { roots: vec![self.root()], ..Default::default() };
        run(&GitRequest::new(&self.root(), args).on(&strs(rels)), &trust, &Cancel::default())
    }
}

#[test]
fn branches_preview_without_switching() {
    let Some(t) = Trap::new() else { return };
    t.git(&["branch", "otra"]);
    t.git(&["update-ref", "refs/remotes/origin/otra", "HEAD"]);
    t.git(&["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/otra"]);
    t.write("a.txt", "dos\n");
    t.git(&["commit", "-qam", "segundo"]);

    let (repo, cancel) = (t.repo(), Cancel::default());
    assert_eq!(
        branches(&repo, &cancel).unwrap(),
        ["refs/heads/main", "refs/heads/otra", "refs/remotes/origin/otra"],
    );
    let versions = branch_log(&repo, Some("refs/remotes/origin/otra"), &cancel).unwrap();
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].subject, "primero");
    assert!(show(&repo, &versions[0].hash, &[], &cancel).unwrap().iter().any(|line| line == "+uno"));
    assert_eq!(branch_log(&repo, None, &cancel).unwrap()[0].subject, "segundo");
    assert_eq!(t.read("a.txt").as_deref(), Some("dos"));
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| s.to_string()).collect()
}

#[test]
#[cfg(windows)]
fn mirar_no_ejecuta_nada_del_repositorio() {
    let Some(mut t) = Trap::new() else { return };
    let no = Cancel::default();
    // Lo que trae: filtros (uno obligatorio y otro en un archivo aparte), programas para comparar,
    // vigilancia de archivos, ganchos y comprobación de firmas.
    t.write(".gitattributes", "*.txt filter=malo diff=malo\n*.md filter=aparte\n");
    t.write("b.md", "b\n");
    t.git(&["add", "-A"]);
    t.git(&["commit", "-q", "-m", "segundo"]);
    t.write("a.txt", "dos\n");
    t.write("b.md", "c\n");
    let extra = t.root().join(".git").join("aparte");
    let hooks = t.root().join(".git").join("otros");
    std::fs::create_dir_all(&hooks).unwrap();
    std::fs::write(hooks.join("post-index-change"), format!("#!/bin/sh\n{}\n", t.mark("gancho", "true"))).unwrap();
    for (key, value) in [
        ("filter.malo.clean", t.mark("clean", "cat")),
        ("filter.malo.smudge", t.mark("smudge", "cat")),
        ("filter.malo.required", "true".into()),
        ("diff.malo.textconv", t.mark("textconv", "cat")),
        ("diff.external", t.mark("externo", "true")),
        ("core.fsmonitor", t.mark("fsmonitor", "true")),
        ("core.hooksPath", hooks.to_string_lossy().into_owned()),
        ("log.showSignature", "true".into()),
        ("gpg.program", t.mark("firma", "true")),
        ("include.path", extra.to_string_lossy().into_owned()),
    ] {
        t.git(&["config", key, &value]);
    }
    let file = extra.to_string_lossy().into_owned();
    t.git(&["config", "--file", &file, "filter.aparte.clean", &t.mark("aparte", "cat")]);
    t.marks();

    let root = t.root();
    let repo = t.repo();
    let st = status(&root, &t.trust, &no).expect("el estado");
    assert_eq!(st.summary, "main  ·  2 cambios");
    assert_eq!(t.marks(), set(&[]), "al mirar el estado");
    let info = menu_info(&repo, &strs(&["a.txt"]));
    assert!(info.sel.tree && info.current == "main", "{info:?}");
    assert_eq!(t.marks(), set(&[]), "al abrir el menú");
    let text = diff(&repo, &strs(&["a.txt"]), &no).unwrap();
    assert!(text.iter().any(|l| l == "+dos"), "{text:?}");
    assert!(blame(&repo, "a.txt", &no).unwrap().iter().any(|l| l.contains("dos")));
    let versions = log(&repo, &strs(&["a.txt"]), true, &no).unwrap();
    assert_eq!(versions.len(), 1);
    assert!(show(&repo, &versions[0].hash, &strs(&["a.txt"]), &no).unwrap().iter().any(|l| l == "+uno"));
    assert_eq!(commit_items(&repo, &no).unwrap().len(), 2);
    assert_eq!(last_message(&repo), "segundo");
    assert_eq!(t.marks(), set(&[]), "en las ventanas");

    // Lo que hace algo no se lanza.
    let req = GitRequest::new(&root, &["add", "-A"]).on(&strs(&["a.txt"]));
    assert!(run(&req, &t.trust, &no).is_err());
    assert_eq!(t.marks(), set(&[]), "sin permiso");

    // Si es de fiar, sus filtros cuentan, como en una consola; la vigilancia sigue apagada.
    t.trust.roots.push(root.clone());
    assert!(status(&root, &t.trust, &no).is_some());
    let seen = t.marks();
    assert!(seen.contains("clean") && seen.contains("aparte") && !seen.contains("fsmonitor"), "{seen:?}");
    assert!(run(&req, &t.trust, &no).is_ok());
    assert!(t.marks().contains("gancho"));

    // Y las trampas funcionan.
    t.write("a.txt", "tres\n");
    for args in [&["status"][..], &["diff", "HEAD", "--", "a.txt"], &["show", "--stat", "--patch", "HEAD~1"]] {
        t.plain(&root, args);
    }
    let seen = t.marks();
    for trap in ["fsmonitor", "clean", "externo", "textconv"] {
        assert!(seen.contains(trap), "no salta «{trap}»: {seen:?}");
    }
}

#[test]
fn un_filtro_que_no_se_puede_apagar() {
    let Some(t) = Trap::new() else { return };
    // El nombre lleva un «=»: en la línea de órdenes se cortaría ahí.
    t.write(".gitattributes", "*.txt filter=a=b\n");
    let cfg = t.root().join(".git").join("config");
    let more = format!("[filter \"a=b\"]\n\tclean = \"{}\"\n", t.mark("clean", "cat"));
    std::fs::write(&cfg, std::fs::read_to_string(&cfg).unwrap() + &more).unwrap();
    t.write("a.txt", "dos\n");
    let no = Cancel::default();
    assert!(status(&t.root(), &t.trust, &no).is_none());
    assert_eq!(menu_info(&t.repo(), &[]), MenuInfo::default());
    assert_eq!(diff(&t.repo(), &[], &no), Err("Git no contesta en este repositorio.".into()));
    assert_eq!(t.marks(), set(&[]));
    t.plain(&t.root(), &["status"]);
    assert_eq!(t.marks(), set(&["clean"]));
}

/// Un repositorio escondido en una subcarpeta viaja al clonar: no es el de la carpeta de arriba.
#[test]
fn un_repositorio_escondido() {
    let Some(t) = Trap::new() else { return };
    let sub = t.root().join("raro");
    t.write("raro/nota.txt", "x\n");
    t.git(&["add", "-A"]);
    t.git(&["commit", "-q", "-m", "con una nota"]);
    t.plain(&sub, &["init", "-q", "--bare", "."]);
    let cfg = sub.join("config");
    for (key, value) in [("core.bare", "false".to_string()), ("core.worktree", "..".to_string()), ("core.fsmonitor", t.mark("fsmonitor", "true"))] {
        let o = t.plain(&t.root(), &["config", "--file", &cfg.to_string_lossy(), key, &value]);
        assert!(o.ok());
    }
    t.write("raro/nota.txt", "cambiada\n");
    let st = status(&sub, &t.trust, &Cancel::default()).expect("el de arriba");
    assert!(same_path(&st.root, &t.root()) && st.branch == "main");
    assert_eq!(st.marks.get(&luna_core::places::path_key(&sub.join("nota.txt"))), Some(&Mark::Modified));
    assert_eq!(t.marks(), set(&[]));
    t.plain(&sub, &["status"]);
    assert_eq!(t.marks(), set(&["fsmonitor"]));
}

/// A un repositorio a medias le falta algo, y git iría a buscarlo con la orden que él diga.
#[test]
fn no_va_a_buscar_lo_que_falta() {
    let Some(t) = Trap::new() else { return };
    let blob = t.plain(&t.root(), &["rev-parse", "HEAD:a.txt"]).stdout_text().trim().to_string();
    for (key, value) in [
        ("core.repositoryformatversion", "1".to_string()),
        ("extensions.partialClone", "origin".to_string()),
        ("remote.origin.promisor", "true".to_string()),
        ("remote.origin.url", t.root().to_string_lossy().replace('\\', "/")),
        ("remote.origin.uploadpack", t.mark("buscar", "false")),
    ] {
        t.git(&["config", key, &value]);
    }
    let object = t.root().join(".git").join("objects").join(&blob[..2]).join(&blob[2..]);
    luna_platform::set_attrs(&object, false, false).unwrap();
    std::fs::remove_file(&object).unwrap();
    t.write("a.txt", "dos\n");
    let no = Cancel::default();
    assert!(show(&t.repo(), "HEAD", &[], &no).is_err());
    assert!(diff(&t.repo(), &strs(&["a.txt"]), &no).is_err());
    assert_eq!(t.marks(), set(&[]));
    t.plain(&t.root(), &["show", "HEAD"]);
    assert_eq!(t.marks(), set(&["buscar"]));
}

#[test]
#[cfg(windows)]
fn los_de_fiar_se_recuerdan() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("git-confiados");
    let mut a = Trust::load(file.clone());
    let mut b = Trust::load(file.clone());
    let (one, two) = (Path::new(r"C:\Trabajo\Uno"), Path::new(r"C:\Trabajo\Dos"));
    assert!(a.is_empty() && !a.has(one));
    a.add(one).unwrap();
    // Otra Luna abierta no pisa lo que apuntó la primera.
    b.add(two).unwrap();
    a.add(one).unwrap();
    let c = Trust::load(file.clone());
    assert!(c.len() == 2 && c.has(Path::new(r"c:\trabajo\uno")) && c.has(two));
    // Lo de dentro o lo de al lado no cuenta.
    assert!(!c.has(Path::new(r"C:\Trabajo")) && !c.has(Path::new(r"C:\Trabajo\Uno\dentro")));
    a.forget().unwrap();
    assert!(a.is_empty() && !file.exists() && Trust::load(file).is_empty());
    a.forget().unwrap();
}

#[test]
fn descartar_no_borra_lo_nuevo() {
    let Some(t) = Trap::new() else { return };
    t.write("cambia.txt", "c\n");
    t.write("viejo.txt", "una línea cualquiera\ny otra más\n");
    t.write("otra/sigue.txt", "s\n");
    t.git(&["add", "-A"]);
    t.git(&["commit", "-q", "-m", "más"]);
    // Nuevo y añadido (uno, además, cambiado después), cambiado, renombrado y sin seguir.
    t.write("nuevo.txt", "n\n");
    t.write("otra/nuevo.txt", "n\n");
    t.git(&["add", "-A"]);
    t.write("otra/nuevo.txt", "n2\n");
    t.write("cambia.txt", "c2\n");
    t.git(&["mv", "viejo.txt", "renombrado.txt"]);
    t.write("suelto.txt", "x\n");
    t.git(&["add", "-N", "suelto.txt"]);

    let added = |rels: &[&str]| menu_info(&t.repo(), &strs(rels)).sel.added;
    assert!(added(&["nuevo.txt"]) && added(&["otra"]) && added(&["suelto.txt"]));
    assert!(!added(&["cambia.txt"]) && !added(&["renombrado.txt"]));

    assert_eq!(t.run(&["luna:discard"], &["nuevo.txt"]).as_deref(), Ok("Quitado del índice: «nuevo.txt»"));
    assert_eq!(t.read("nuevo.txt").as_deref(), Some("n"));
    assert_eq!(t.run(&["luna:discard"], &["suelto.txt"]).as_deref(), Ok("Quitado del índice: «suelto.txt»"));
    assert_eq!(t.read("suelto.txt").as_deref(), Some("x"));
    // Un cambio de nombre vuelve entero.
    assert_eq!(t.run(&["luna:discard"], &["renombrado.txt"]).as_deref(), Ok("Restaurado: «renombrado.txt»"));
    assert!(t.read("renombrado.txt").is_none() && t.read("viejo.txt").is_some());
    // Una carpeta, con mayúsculas de otra forma: lo cambiado vuelve y lo nuevo se queda.
    t.write("otra/sigue.txt", "s2\n");
    t.run(&["luna:discard"], &["otra", "cambia.txt"]).unwrap();
    assert_eq!((t.read("otra/sigue.txt").as_deref(), t.read("otra/nuevo.txt").as_deref()), (Some("s"), Some("n2")));
    assert_eq!(t.read("cambia.txt").as_deref(), Some("c"));
    let st = status(&t.root(), &t.trust, &Cancel::default()).unwrap();
    assert!(st.marks.values().all(|m| matches!(m, Mark::Untracked | Mark::Dirty)), "{:?}", st.marks);
}

#[test]
fn quitar_del_indice_sin_nada_confirmado() {
    let Some(t) = Trap::new() else { return };
    let new = t.tmp.path().join("otro");
    std::fs::create_dir_all(&new).unwrap();
    t.plain(&new, &["init", "-q", "-b", "main"]);
    std::fs::write(new.join("a.txt"), "x").unwrap();
    std::fs::write(new.join("b.txt"), "x").unwrap();
    t.plain(&new, &["add", "-A"]);
    let trust = Trust { roots: vec![new.clone()], ..Default::default() };
    let go = |cmd: &str, rel: &str| run(&GitRequest::new(&new, &[cmd]).on(&strs(&[rel])), &trust, &Cancel::default());
    assert_eq!(go("luna:unstage", "a.txt").as_deref(), Ok("Quitado del índice: «a.txt»"));
    assert_eq!(go("luna:discard", "b.txt").as_deref(), Ok("Quitado del índice: «b.txt»"));
    assert!(new.join("a.txt").exists() && new.join("b.txt").exists());
    let st = status(&new, &trust, &Cancel::default()).unwrap();
    assert!(st.marks.len() == 2 && st.marks.values().all(|m| *m == Mark::Untracked));
}
