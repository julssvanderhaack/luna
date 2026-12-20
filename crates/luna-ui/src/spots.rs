//! Dónde queda cada pieza que no lleva texto (botones, flechas, iconos), para que las pruebas
//! la encuentren. En Luna no hace nada.

use egui::Rect;

#[cfg(test)]
thread_local! {
    static SEEN: std::cell::RefCell<Vec<(&'static str, Rect)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Apunta que la pieza `name` se ha pintado en `r`.
#[cfg(not(test))]
#[inline(always)]
pub fn mark(_name: &'static str, _r: Rect) {}

#[cfg(test)]
pub fn mark(name: &'static str, r: Rect) {
    SEEN.with_borrow_mut(|v| v.push((name, r)));
}

/// Un fotograma nuevo.
#[cfg(test)]
pub fn clear() {
    SEEN.with_borrow_mut(|v| v.clear());
}

/// Todas las que se llaman así en el último fotograma, en el orden en que se pintaron.
#[cfg(test)]
pub fn all(name: &str) -> Vec<Rect> {
    SEEN.with_borrow(|v| v.iter().filter(|(n, _)| *n == name).map(|x| x.1).collect())
}

/// La única que se llama así.
#[cfg(test)]
pub fn one(name: &str) -> Rect {
    let v = all(name);
    assert_eq!(v.len(), 1, "«{name}»: {v:?}");
    v[0]
}
