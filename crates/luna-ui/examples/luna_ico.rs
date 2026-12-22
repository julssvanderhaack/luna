//! Genera a partir de `luna.png` el icono del ejecutable y el de Linux (256 px):
//! `cargo run -p luna-ui --example luna_ico -- <salida.ico> [icono.png]`.

fn main() {
    let mut args = std::env::args().skip(1);
    let ico = args.next().expect("falta la ruta del .ico");
    std::fs::write(&ico, luna_ui::logo::ico()).expect("no se pudo escribir el .ico");
    if let Some(png) = args.next() {
        let px = luna_ui::logo::rgba(256);
        image::RgbaImage::from_raw(256, 256, px).expect("tamaño").save(&png).expect("no se pudo escribir el .png");
    }
}
