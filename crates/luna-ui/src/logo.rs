//! Icono de Luna para la ventana, el menú y «Acerca de».

use image::{imageops, ImageFormat, RgbaImage};
use std::sync::OnceLock;

const PNG: &[u8] = include_bytes!("../assets/luna.png");

/// RGBA sin premultiplicar, `size` × `size` píxeles.
pub fn rgba(size: u32) -> Vec<u8> {
    static SOURCE: OnceLock<Option<RgbaImage>> = OnceLock::new();
    SOURCE.get_or_init(|| image::load_from_memory_with_format(PNG, ImageFormat::Png).ok().map(|img| img.into_rgba8()))
        .as_ref()
        .map_or_else(|| vec![0; (size * size * 4) as usize], |img| {
            imageops::resize(img, size, size, imageops::FilterType::Lanczos3).into_raw()
        })
}

/// Imagen para una textura de egui.
pub fn image(size: u32) -> egui::ColorImage {
    let n = size as usize;
    egui::ColorImage::from_rgba_unmultiplied([n, n], &rgba(size))
}

/// Archivo `.ico` con los tamaños que usa Windows (16 a 256 px), en mapas de bits de 32 bits.
pub fn ico() -> Vec<u8> {
    const SIZES: [u32; 7] = [16, 20, 24, 32, 48, 64, 256];
    let images: Vec<Vec<u8>> = SIZES
        .iter()
        .map(|&s| {
            let px = rgba(s);
            let mut out = Vec::new();
            // BITMAPINFOHEADER; el alto cuenta la imagen y la máscara.
            out.extend_from_slice(&40u32.to_le_bytes());
            out.extend_from_slice(&(s as i32).to_le_bytes());
            out.extend_from_slice(&((s * 2) as i32).to_le_bytes());
            out.extend_from_slice(&1u16.to_le_bytes());
            out.extend_from_slice(&32u16.to_le_bytes());
            out.extend_from_slice(&[0u8; 24]);
            // Píxeles BGRA de abajo arriba.
            for y in (0..s).rev() {
                for x in 0..s {
                    let i = ((y * s + x) * 4) as usize;
                    out.extend_from_slice(&[px[i + 2], px[i + 1], px[i], px[i + 3]]);
                }
            }
            // Máscara AND (toda a cero: manda el canal alfa), filas alineadas a 32 bits.
            let row = s.div_ceil(32) * 4;
            out.extend(std::iter::repeat_n(0u8, (row * s) as usize));
            out
        })
        .collect();
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(SIZES.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * SIZES.len() as u32;
    for (s, data) in SIZES.iter().zip(&images) {
        let dim = if *s >= 256 { 0 } else { *s as u8 };
        out.extend_from_slice(&[dim, dim, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for data in images {
        out.extend_from_slice(&data);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dibuja_el_icono() {
        let px = rgba(64);
        assert_eq!(px.len(), 64 * 64 * 4);
        // Esquina transparente (cuadrado redondeado) y centro opaco.
        assert_eq!(px[3], 0);
        let c = ((32 * 64 + 32) * 4) as usize;
        // El filtro Lanczos puede variar el alfa unos niveles al reducir el PNG.
        assert!(px[c + 3] >= 250, "alfa central: {}", px[c + 3]);
        // El fondo es el azul de la noche, no un color cualquiera.
        let edge = ((32 * 64 + 6) * 4) as usize;
        assert!(px[edge + 2] > px[edge], "azul > rojo en el cielo");
    }

    #[test]
    fn ico_valido() {
        let ico = ico();
        assert_eq!(&ico[..4], &[0, 0, 1, 0]);
        assert_eq!(u16::from_le_bytes([ico[4], ico[5]]), 7);
    }
}
