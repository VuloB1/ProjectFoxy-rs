use crate::adjust::{apply_adjust, AdjustOp};
use crate::pixels::{box_blur, luma, to_byte, Pixels};

#[derive(Clone, Debug)]
pub struct EffectParam {
    pub label: &'static str,
    pub min: f64,
    pub max: f64,
    pub def: f64,
    pub depends_on: Option<usize>,
    pub depends_mask: u32,
}

#[derive(Clone, Debug)]
pub struct EffectSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub params: Vec<EffectParam>,
}

fn p(label: &'static str, min: f64, max: f64, def: f64) -> EffectParam {
    EffectParam {
        label,
        min,
        max,
        def,
        depends_on: None,
        depends_mask: 0,
    }
}

fn when(mut param: EffectParam, on: usize, values: &[u32]) -> EffectParam {
    param.depends_on = Some(on);
    param.depends_mask = values.iter().fold(0, |mask, value| mask | (1u32 << value));
    param
}

pub fn param_shown(spec: &EffectSpec, values: &[f64], index: usize) -> bool {
    let Some(param) = spec.params.get(index) else {
        return false;
    };
    let Some(on) = param.depends_on else {
        return true;
    };
    let current = values
        .get(on)
        .copied()
        .unwrap_or(spec.params.get(on).map(|p| p.def).unwrap_or(0.0))
        .round() as i32;
    current >= 0 && current < 32 && (param.depends_mask & (1u32 << current as u32)) != 0
}

pub fn param_toggle(param: &EffectParam) -> bool {
    param.min == 0.0 && param.max == 1.0
}

const BLEND_NAMES: &[&str] = &[
    "Normal", "Oscurecer", "Multiplicar", "Subexponer color", "Subexposición lineal", "Aclarar", "Trama",
    "Sobreexponer color", "Añadir", "Superponer", "Luz suave", "Luz fuerte", "Luz intensa", "Luz focal",
    "Mezcla definida", "Diferencia", "Exclusión", "Xor", "Tono", "Saturación", "Color", "Luminosidad",
];
const MOTIF_NAMES: &[&str] = &[
    "Puntos", "Puntos alternados", "Rayas horizontales", "Rayas verticales", "Rayas diagonales", "Tablero",
    "Tartán", "Rombos", "Zigzag", "Olas", "Ladrillos", "Panal", "Triángulos", "Estrellas", "Cruces", "Escamas",
    "Espiga", "Camuflaje", "Papel", "Cuadrícula fina", "Guijarros", "Cuadrados",
];
const GRADIENT_NAMES: &[&str] = &[
    "Personalizado", "Atardecer", "Océano", "Bosque", "Fuego", "Hielo", "Lavanda", "Aurora", "Caramelo",
    "Medianoche", "Oro", "Plata", "Neón", "Menta", "Rosa", "Sepia", "Cielo", "Blanco a negro",
];
const FILL_NAMES: &[&str] = &["Color", "Degradado", "Arcoíris"];

pub fn choice_options(id: &str, label: &str) -> Option<&'static [&'static str]> {
    Some(match (id, label) {
        (_, "Fusión") => BLEND_NAMES,
        ("grain", "Tipo") => &["Uniforme", "Gaussiano", "Impulso", "Laplaciano"],
        ("document", "Tipo") => &["Quitar sombras", "Blanco y negro", "Color", "Texto"],
        ("dehaze", "Luz ambiente") => &["Automática", "Blanca"],
        ("halftoneprint", "Tinta") => &["Color (CMY)", "Color (CMYK)", "Negro"],
        ("halftoneprint", "Forma del punto") => &["Círculo", "Cuadrado", "Rombo", "Línea"],
        ("lines", "Patrón") => &["Horizontales", "Verticales", "Cuadrícula", "Diagonales", "Cuadrícula girada"],
        ("rings", "Forma") => &["Círculos", "Cuadrados", "Rombos", "Hexágonos"],
        ("speed", "Estilo") => &["Regulares", "Afiladas", "Finas", "Ráfaga"],
        ("gradient", "Tipo") => &["Lineal", "Radial", "Cónico", "Rombo", "Reflejado", "Cuadrado"],
        ("gradient", "Degradado") => GRADIENT_NAMES,
        ("pattern", "Motivo") => MOTIF_NAMES,
        ("edgeline", "Estilo") => &["Continua", "Guiones", "Puntos", "Guion y punto", "Doble"],
        ("bokeh", "Forma") => &["Círculo", "Hexágono", "Pentágono", "Corazón", "Estrella", "Anillo"],
        ("bokeh", "Colores") => &["De la imagen", "Un tinte", "Arcoíris"],
        ("bokeh", "Distribución") => &["Toda la imagen", "Hacia los bordes", "En el centro", "Abajo", "Arriba"],
        ("flare", "Rayos") => &["Ninguno", "Cruz", "Estrella", "Anamórfico"],
        ("leak", "Estilo") => &["Cálida", "Rosa", "Dorada", "Azul y violeta", "Menta", "Arcoíris"],
        ("sparkles", "Puntas") => &["4 puntas", "6 puntas", "8 puntas"],
        ("sparkles", "Colocación") => &["Al azar", "En las luces"],
        ("perspective", "Fondo") => &["Transparente", "Color"],
        ("frame", "Forma") => &["Rectángulo", "Elipse", "Hexágono", "Octágono", "Rombo", "Triángulo", "Estrella", "Corazón"],
        ("frame", "Esquinas") => &["Redondas", "Suaves", "Cortadas", "Cóncavas"],
        ("frame", "Fondo") => &["Color", "Degradado", "Transparente", "Foto desenfocada"],
        ("caption", "Posición") => &["Franja arriba", "Franja abajo", "Sobre la imagen, arriba", "Sobre la imagen, abajo"],
        ("caption", "Alineación") => &["Centrado", "Izquierda", "Derecha"],
        ("caption", "Letra") => &["Arial", "Impact", "Segoe UI", "Georgia", "Times New Roman", "Comic Sans MS", "Courier New"],
        (_, "Relleno") => FILL_NAMES,
        _ => return None,
    })
}

fn gradient_preset(index: i32) -> (f64, f64, bool, f64) {
    match index {
        1 => (0xFF512F as f64, 0xDD2476 as f64, true, 0xF09819 as f64),
        2 => (0x2E3192 as f64, 0x1BFFFF as f64, false, 0.0),
        3 => (0x134E5E as f64, 0x71B280 as f64, false, 0.0),
        4 => (0x200122 as f64, 0xFFE100 as f64, true, 0xFF5E00 as f64),
        5 => (0xE6DADA as f64, 0x274046 as f64, false, 0.0),
        6 => (0xDA22FF as f64, 0x9733EE as f64, false, 0.0),
        7 => (0x00C9FF as f64, 0x92FE9D as f64, false, 0.0),
        8 => (0xFF61D2 as f64, 0xFE9090 as f64, false, 0.0),
        9 => (0x0F0C29 as f64, 0x24243E as f64, true, 0x302B63 as f64),
        10 => (0xF7971E as f64, 0xFFD200 as f64, false, 0.0),
        11 => (0xBDC3C7 as f64, 0x2C3E50 as f64, false, 0.0),
        12 => (0xFF00FF as f64, 0x00FFFF as f64, false, 0.0),
        13 => (0x00B09B as f64, 0x96C93D as f64, false, 0.0),
        14 => (0xFF9A9E as f64, 0xFECFEF as f64, false, 0.0),
        15 => (0x704214 as f64, 0xE8D5B0 as f64, false, 0.0),
        16 => (0x1E3C72 as f64, 0xA1C4FD as f64, true, 0x2A5298 as f64),
        17 => (0xFFFFFF as f64, 0x000000 as f64, false, 0.0),
        _ => (16746536.0, 2646271.0, false, 16777215.0),
    }
}

pub fn all_effects() -> Vec<EffectSpec> {
    vec![
        EffectSpec { id: "blur", name: "Gaussiano", group: "blur", params: vec![p("Radio", 0.0, 100.0, 60.0)] },
        EffectSpec { id: "motion", name: "Movimiento", group: "blur", params: vec![p("Distancia", 0.0, 100.0, 50.0), p("Ángulo", -90.0, 90.0, 0.0)] },
        EffectSpec { id: "zoom", name: "Zoom", group: "blur", params: vec![p("Cantidad", 0.0, 100.0, 60.0), p("Centro X", -100.0, 100.0, 0.0), p("Centro Y", -100.0, 100.0, 0.0)] },
        EffectSpec { id: "spin", name: "Giratorio", group: "blur", params: vec![p("Cantidad", 0.0, 100.0, 60.0), p("Centro X", -100.0, 100.0, 0.0), p("Centro Y", -100.0, 100.0, 0.0)] },
        EffectSpec { id: "denoise", name: "Quitar ruido", group: "blur", params: vec![p("Luminancia", 0.0, 100.0, 50.0), p("Color", 0.0, 100.0, 60.0)] },
        EffectSpec { id: "median", name: "Mediana", group: "blur", params: vec![p("Radio", 1.0, 2.0, 1.0)] },
        EffectSpec { id: "posterize", name: "Posterizar", group: "style", params: vec![p("Niveles", 2.0, 16.0, 4.0)] },
        EffectSpec { id: "threshold", name: "Umbral", group: "style", params: vec![p("Nivel", 0.0, 255.0, 128.0)] },
        EffectSpec { id: "emboss", name: "Relieve", group: "style", params: vec![p("Profundidad", 0.0, 100.0, 50.0), p("Ángulo", -180.0, 180.0, 135.0), p("Color", 0.0, 100.0, 0.0)] },
        EffectSpec { id: "edges", name: "Bordes", group: "style", params: vec![p("Intensidad", 0.0, 100.0, 50.0), p("Fondo claro", 0.0, 1.0, 0.0)] },
        EffectSpec { id: "sketch", name: "Lápiz", group: "style", params: vec![p("Trazo", 0.0, 100.0, 30.0), p("Color", 0.0, 100.0, 0.0)] },
        EffectSpec { id: "halftone", name: "Punteado", group: "style", params: vec![p("Tamaño", 0.0, 100.0, 35.0), p("Ángulo", -90.0, 90.0, 45.0), p("Color", 0.0, 1.0, 0.0)] },
        EffectSpec { id: "pixelate", name: "Mosaico", group: "style", params: vec![p("Tamaño", 0.0, 100.0, 40.0)] },
        EffectSpec { id: "pixelize", name: "Pixelizar", group: "style", params: vec![p("Tamaño", 0.0, 100.0, 40.0)] },
        EffectSpec { id: "crystallize", name: "Cristalizar", group: "style", params: vec![p("Tamaño", 0.0, 100.0, 40.0)] },
        EffectSpec { id: "negative", name: "Negativo", group: "style", params: vec![] },
        EffectSpec { id: "fisheye", name: "Ojo de pez", group: "distort", params: vec![p("Cantidad", -100.0, 100.0, 40.0), p("Centro X", -100.0, 100.0, 0.0), p("Centro Y", -100.0, 100.0, 0.0)] },
        EffectSpec { id: "swirl", name: "Remolino", group: "distort", params: vec![p("Ángulo", -720.0, 720.0, 180.0), p("Radio", 10.0, 100.0, 70.0), p("Centro X", -100.0, 100.0, 0.0), p("Centro Y", -100.0, 100.0, 0.0)] },
        EffectSpec { id: "wave", name: "Onda", group: "distort", params: vec![p("Amplitud", 0.0, 100.0, 40.0), p("Longitud", 5.0, 100.0, 30.0), p("Dirección", 0.0, 90.0, 0.0)] },
        EffectSpec { id: "frosted", name: "Vidrio", group: "distort", params: vec![p("Cantidad", 0.0, 100.0, 55.0)] },
        EffectSpec { id: "vignette", name: "Viñeta", group: "finish", params: vec![p("Cantidad", -100.0, 100.0, 50.0), p("Tamaño", 0.0, 100.0, 50.0), p("Suavidad", 0.0, 100.0, 50.0), p("Redondez", -100.0, 100.0, 0.0), p("Centro X", -100.0, 100.0, 0.0), p("Centro Y", -100.0, 100.0, 0.0)] },
        EffectSpec { id: "grain", name: "Grano y ruido", group: "finish", params: vec![p("Cantidad", 0.0, 100.0, 40.0), p("Tamaño", 0.0, 100.0, 0.0), p("Tipo", 0.0, 3.0, 1.0), p("Monocromático", 0.0, 1.0, 0.0)] },
        EffectSpec { id: "bw", name: "Blanco y negro", group: "color", params: vec![p("Rojos", -200.0, 300.0, 40.0), p("Amarillos", -200.0, 300.0, 60.0), p("Verdes", -200.0, 300.0, 40.0), p("Cianes", -200.0, 300.0, 60.0), p("Azules", -200.0, 300.0, 20.0), p("Magentas", -200.0, 300.0, 80.0), p("Tinte", 0.0, 1.0, 0.0), when(p("Color del tinte", 0.0, 16777215.0, 9864515.0), 6, &[1]), when(p("Fuerza del tinte", 0.0, 100.0, 100.0), 6, &[1])] },
        EffectSpec { id: "dehaze", name: "Borrar niebla", group: "color", params: vec![p("Cantidad", 0.0, 150.0, 50.0), p("Aclarar sombras", 0.0, 100.0, 0.0), p("Zona", 0.0, 100.0, 40.0), p("Luz ambiente", 0.0, 1.0, 0.0)] },
        EffectSpec { id: "document", name: "Mejorar documento", group: "color", params: vec![p("Tipo", 0.0, 3.0, 0.0), p("Radio", 0.0, 100.0, 50.0), when(p("Intensidad", 0.0, 100.0, 50.0), 0, &[1, 2, 3]), when(p("Sombra", 0.0, 100.0, 100.0), 0, &[1, 2]), when(p("Mantener color", 0.0, 1.0, 0.0), 0, &[0])] },
        EffectSpec { id: "chromatic", name: "Aberración cromática", group: "color", params: vec![p("Rojo / Cian", -100.0, 100.0, 60.0), p("Azul / Amarillo", -100.0, 100.0, 0.0), p("Centro X", -100.0, 100.0, 0.0), p("Centro Y", -100.0, 100.0, 0.0)] },
        EffectSpec { id: "cellophane", name: "Celofán", group: "color", params: vec![p("Cantidad", 0.0, 100.0, 50.0), p("Ángulo", -180.0, 180.0, 0.0)] },
        EffectSpec { id: "halftoneprint", name: "Semitono", group: "style", params: vec![p("Tamaño", 0.0, 100.0, 80.0), p("Tinta", 0.0, 2.0, 0.0), p("Forma del punto", 0.0, 3.0, 0.0), p("Ángulo", -45.0, 45.0, 0.0), p("Ganancia de punto", 0.0, 100.0, 0.0), p("Papel", 0.0, 16777215.0, 16777215.0)] },
        EffectSpec { id: "lines", name: "Líneas", group: "pattern", params: vec![p("Densidad", 1.0, 100.0, 50.0), p("Grosor", 1.0, 100.0, 25.0), p("Patrón", 0.0, 4.0, 2.0), when(p("Ángulo", -90.0, 90.0, 45.0), 2, &[3, 4]), p("Opacidad", 0.0, 100.0, 80.0), p("Color", 0.0, 16777215.0, 16777215.0), p("Desfase", 0.0, 100.0, 0.0), p("Relleno", 0.0, 2.0, 0.0), when(p("Segundo color", 0.0, 16777215.0, 2646271.0), 7, &[1]), p("Fusión", 0.0, 21.0, 0.0)] },
        EffectSpec { id: "rings", name: "Círculos concéntricos", group: "pattern", params: vec![p("Forma", 0.0, 3.0, 0.0), p("Densidad", 1.0, 100.0, 50.0), p("Grosor", 1.0, 100.0, 25.0), p("Radio interior", 0.0, 100.0, 30.0), p("Radio exterior", 0.0, 100.0, 100.0), p("Centro X", 0.0, 100.0, 50.0), p("Centro Y", 0.0, 100.0, 50.0), p("Color", 0.0, 16777215.0, 16777215.0), p("Opacidad", 0.0, 100.0, 80.0), p("Relleno", 0.0, 2.0, 0.0), when(p("Segundo color", 0.0, 16777215.0, 2646271.0), 9, &[1]), p("Fusión", 0.0, 21.0, 0.0)] },
        EffectSpec { id: "speed", name: "Líneas de velocidad", group: "pattern", params: vec![p("Estilo", 0.0, 3.0, 1.0), p("Cantidad", 3.0, 400.0, 70.0), p("Grosor", 1.0, 100.0, 45.0), p("Radio interior", 0.0, 100.0, 30.0), p("Radio exterior", 0.0, 100.0, 100.0), p("Centro X", 0.0, 100.0, 50.0), p("Centro Y", 0.0, 100.0, 50.0), p("Color", 0.0, 16777215.0, 16777215.0), p("Opacidad", 0.0, 100.0, 90.0), p("Variación", 0.0, 100.0, 60.0), p("Semilla", 1.0, 99.0, 7.0), p("Relleno", 0.0, 2.0, 0.0), when(p("Segundo color", 0.0, 16777215.0, 2646271.0), 11, &[1]), p("Fusión", 0.0, 21.0, 0.0)] },
        EffectSpec { id: "gradient", name: "Relleno de degradado", group: "pattern", params: vec![p("Tipo", 0.0, 5.0, 0.0), when(p("Color inicial", 0.0, 16777215.0, 16746536.0), 11, &[0]), when(p("Color final", 0.0, 16777215.0, 2646271.0), 11, &[0]), p("Invertir", 0.0, 1.0, 0.0), p("Ángulo", -180.0, 180.0, 0.0), p("Escala", 5.0, 400.0, 100.0), p("Centro X", 0.0, 100.0, 50.0), p("Centro Y", 0.0, 100.0, 50.0), p("Opacidad", 0.0, 100.0, 100.0), when(p("Color central", 0.0, 1.0, 0.0), 11, &[0]), when(p("Color del centro", 0.0, 16777215.0, 16777215.0), 9, &[1]), p("Degradado", 0.0, 17.0, 1.0), p("Fusión", 0.0, 21.0, 9.0)] },
        EffectSpec { id: "pattern", name: "Relleno de motivo", group: "pattern", params: vec![p("Motivo", 0.0, 21.0, 0.0), p("Color del motivo", 0.0, 16777215.0, 1973790.0), p("Color de fondo", 0.0, 16777215.0, 16777215.0), p("Escala", 10.0, 400.0, 100.0), p("Rotar", -180.0, 180.0, 0.0), p("Desplazamiento X", -100.0, 100.0, 0.0), p("Desplazamiento Y", -100.0, 100.0, 0.0), p("Opacidad", 0.0, 100.0, 50.0), p("Fusión", 0.0, 21.0, 0.0)] },
        EffectSpec { id: "edgeline", name: "Línea de borde", group: "pattern", params: vec![p("Grosor", 1.0, 100.0, 25.0), p("Margen", 0.0, 100.0, 12.0), p("Redondez", 0.0, 100.0, 0.0), p("Estilo", 0.0, 4.0, 0.0), p("Color", 0.0, 16777215.0, 16777215.0), p("Opacidad", 0.0, 100.0, 100.0), p("Fusión", 0.0, 21.0, 0.0)] },
        EffectSpec { id: "bokeh", name: "Bokeh", group: "light", params: vec![p("Cantidad", 0.0, 100.0, 45.0), p("Tamaño", 0.0, 100.0, 40.0), p("Variación de tamaño", 0.0, 100.0, 60.0), p("Forma", 0.0, 5.0, 0.0), p("Suavidad del borde", 0.0, 100.0, 30.0), p("Brillo", 0.0, 100.0, 70.0), p("Distribución", 0.0, 4.0, 0.0), p("Borde brillante", 0.0, 100.0, 35.0), p("Colores", 0.0, 2.0, 0.0), when(p("Tinte", 0.0, 16777215.0, 16768426.0), 8, &[1]), p("Semilla", 1.0, 99.0, 4.0), p("Fusión", 0.0, 21.0, 6.0)] },
        EffectSpec { id: "flare", name: "Destello de lente", group: "light", params: vec![p("Posición X", 0.0, 100.0, 72.0), p("Posición Y", 0.0, 100.0, 28.0), p("Brillo", 0.0, 100.0, 75.0), p("Tamaño", 0.0, 100.0, 50.0), p("Rayos", 0.0, 3.0, 2.0), when(p("Largo de los rayos", 0.0, 100.0, 55.0), 4, &[1, 2, 3]), p("Reflejos", 0.0, 100.0, 60.0), p("Halo", 0.0, 100.0, 50.0), p("Color", 0.0, 16777215.0, 16774600.0), p("Arcoíris", 0.0, 100.0, 40.0), p("Giro", -90.0, 90.0, 0.0), p("Fusión", 0.0, 21.0, 6.0)] },
        EffectSpec { id: "leak", name: "Fuga de luz", group: "light", params: vec![p("Estilo", 0.0, 5.0, 0.0), p("Origen", 0.0, 360.0, 215.0), p("Tamaño", 0.0, 100.0, 55.0), p("Intensidad", 0.0, 100.0, 75.0), p("Rayas de película", 0.0, 100.0, 35.0), p("También del lado opuesto", 0.0, 1.0, 0.0), p("Semilla", 1.0, 99.0, 3.0), p("Fusión", 0.0, 21.0, 6.0)] },
        EffectSpec { id: "beams", name: "Rayos de luz", group: "light", params: vec![p("Origen X", 0.0, 100.0, 18.0), p("Origen Y", 0.0, 100.0, 4.0), p("Brillo", 0.0, 100.0, 65.0), p("Dirección", -180.0, 180.0, 52.0), p("Abertura", 5.0, 180.0, 70.0), p("Cantidad de rayos", 1.0, 30.0, 9.0), p("Longitud", 0.0, 100.0, 70.0), p("Suavidad", 0.0, 100.0, 55.0), p("Color", 0.0, 16777215.0, 16774344.0), p("Variación", 0.0, 100.0, 60.0), p("Semilla", 1.0, 99.0, 6.0), p("Fusión", 0.0, 21.0, 6.0)] },
        EffectSpec { id: "dust", name: "Polvo y partículas", group: "light", params: vec![p("Cantidad", 0.0, 100.0, 50.0), p("Tamaño", 0.0, 100.0, 35.0), p("Brillo", 0.0, 100.0, 70.0), p("Color", 0.0, 16777215.0, 16774364.0), p("Variación", 0.0, 100.0, 60.0), p("Desenfoque", 0.0, 100.0, 40.0), p("Semilla", 1.0, 99.0, 9.0), p("Fusión", 0.0, 21.0, 6.0)] },
        EffectSpec { id: "sparkles", name: "Destellos", group: "light", params: vec![p("Cantidad", 1.0, 100.0, 22.0), p("Tamaño", 0.0, 100.0, 45.0), p("Puntas", 0.0, 2.0, 0.0), p("Brillo", 0.0, 100.0, 80.0), p("Color", 0.0, 16777215.0, 16775406.0), p("Giro", -90.0, 90.0, 0.0), p("Colocación", 0.0, 1.0, 1.0), p("Semilla", 1.0, 99.0, 2.0), p("Fusión", 0.0, 21.0, 6.0)] },
        EffectSpec { id: "glow", name: "Resplandor", group: "light", params: vec![p("Umbral", 0.0, 100.0, 55.0), p("Radio", 0.0, 100.0, 45.0), p("Intensidad", 0.0, 100.0, 80.0), p("Color", 0.0, 16777215.0, 16774364.0), p("Centro X", -100.0, 100.0, 0.0), p("Centro Y", -100.0, 100.0, 0.0), p("Fusión", 0.0, 21.0, 6.0)] },
        EffectSpec { id: "spotlight", name: "Foco de luz", group: "light", params: vec![p("Posición X", 0.0, 100.0, 50.0), p("Posición Y", 0.0, 100.0, 42.0), p("Radio", 0.0, 100.0, 45.0), p("Luz", -100.0, 100.0, 35.0), p("Suavidad", 0.0, 100.0, 55.0), p("Oscurecer fuera", 0.0, 100.0, 45.0), p("Color", 0.0, 16777215.0, 16774354.0)] },
        EffectSpec { id: "stretch", name: "Estirar", group: "distort", params: vec![p("Guía izquierda", 0.0, 100.0, 35.0), p("Guía derecha", 0.0, 100.0, 65.0), p("Guía superior", 0.0, 100.0, 35.0), p("Guía inferior", 0.0, 100.0, 65.0), p("Horizontal", 10.0, 300.0, 150.0), p("Vertical", 10.0, 300.0, 100.0), p("Transición", 0.0, 100.0, 0.0), p("Mantener el tamaño", 0.0, 1.0, 0.0)] },
        EffectSpec { id: "perspective", name: "Perspectiva", group: "distort", params: vec![p("Vertical", -100.0, 100.0, 35.0), p("Horizontal", -100.0, 100.0, 0.0), p("Recortar bordes", 0.0, 1.0, 0.0), p("Fondo", 0.0, 1.0, 0.0), when(p("Color de fondo", 0.0, 16777215.0, 16777215.0), 3, &[1])] },
        EffectSpec { id: "lens", name: "Corrección de lente", group: "distort", params: vec![p("Fuerza", 0.0, 100.0, 100.0)] },
        EffectSpec { id: "frame", name: "Marco", group: "distort", params: vec![p("Forma", 0.0, 7.0, 0.0), p("Esquinas", 0.0, 3.0, 0.0), p("Redondez", 0.0, 100.0, 14.0), p("Esquinas activas", 0.0, 15.0, 15.0), p("Contorno", 0.0, 40.0, 3.0), p("Color del contorno", 0.0, 16777215.0, 16777215.0), p("Opacidad del contorno", 0.0, 100.0, 100.0), p("Contorno hacia adentro", 0.0, 1.0, 0.0), p("Margen", 0.0, 50.0, 0.0), p("Mantener el tamaño", 0.0, 1.0, 0.0), p("Sombra", 0.0, 100.0, 35.0), p("Color de la sombra", 0.0, 16777215.0, 0.0), p("Distancia de la sombra", 0.0, 20.0, 3.0), p("Desenfoque de la sombra", 0.0, 30.0, 4.0), p("Ángulo de la sombra", -180.0, 180.0, 45.0), p("Fondo", 0.0, 3.0, 2.0), when(p("Color de fondo", 0.0, 16777215.0, 16777215.0), 15, &[0, 1]), when(p("Segundo color", 0.0, 16777215.0, 7895162.0), 15, &[1]), when(p("Ángulo del degradado", -180.0, 180.0, 90.0), 15, &[1]), when(p("Opacidad del fondo", 0.0, 100.0, 100.0), 15, &[0, 1]), when(p("Desenfoque del fondo", 0.0, 30.0, 6.0), 15, &[3])] },
        EffectSpec { id: "caption", name: "Leyenda", group: "finish", params: vec![p("Posición", 0.0, 3.0, 0.0), p("Tamaño del texto", 1.0, 30.0, 7.0), p("Margen", 0.0, 15.0, 3.0), p("Alineación", 0.0, 2.0, 0.0), p("Letra", 0.0, 6.0, 0.0), p("Negrita", 0.0, 1.0, 1.0), p("Color del texto", 0.0, 16777215.0, 0.0), when(p("Color de la franja", 0.0, 16777215.0, 16777215.0), 0, &[0, 1]), p("Contorno", 0.0, 1.0, 0.0), when(p("Color del contorno", 0.0, 16777215.0, 0.0), 8, &[1]), when(p("Grosor del contorno", 2.0, 30.0, 8.0), 8, &[1])] },
    ]
}

pub fn find_effect(id: &str) -> Option<EffectSpec> {
    all_effects().into_iter().find(|e| e.id == id)
}

pub fn default_values(spec: &EffectSpec) -> Vec<f64> {
    spec.params.iter().map(|p| p.def).collect()
}

/// A named set of values, addressed by parameter label.
pub type Preset = (&'static str, &'static [(&'static str, f64)]);

macro_rules! bw {
    ($name:expr, $r:expr, $y:expr, $g:expr, $c:expr, $b:expr, $m:expr) => {
        ($name, &[("Rojos", $r), ("Amarillos", $y), ("Verdes", $g), ("Cianes", $c), ("Azules", $b), ("Magentas", $m)])
    };
}
macro_rules! bokeh {
    ($name:expr, $shape:expr, $soft:expr, $rim:expr $(, $extra:expr)*) => {
        ($name, &[("Forma", $shape), ("Suavidad del borde", $soft), ("Borde brillante", $rim) $(, $extra)*])
    };
}
macro_rules! flare {
    ($name:expr, $rays:expr, $long:expr, $ghosts:expr, $halo:expr, $color:expr $(, $extra:expr)*) => {
        ($name, &[("Rayos", $rays), ("Largo de los rayos", $long), ("Reflejos", $ghosts), ("Halo", $halo), ("Color", $color as f64) $(, $extra)*])
    };
}
macro_rules! dust {
    ($name:expr, $n:expr, $size:expr, $blur:expr, $light:expr $(, $extra:expr)*) => {
        ($name, &[("Cantidad", $n), ("Tamaño", $size), ("Desenfoque", $blur), ("Brillo", $light) $(, $extra)*])
    };
}

const WHITE: f64 = 16777215.0;

pub fn presets(id: &str) -> &'static [Preset] {
    match id {
        "bw" => &[
            bw!("Predeterminada", 40.0, 60.0, 40.0, 60.0, 20.0, 80.0),
            bw!("Neutro", 30.0, 89.0, 59.0, 70.0, 11.0, 41.0),
            bw!("Filtro rojo", 120.0, 110.0, -10.0, -50.0, 0.0, 120.0),
            bw!("Filtro amarillo", 120.0, 110.0, 40.0, -30.0, 0.0, 70.0),
            bw!("Filtro verde", 50.0, 120.0, 90.0, 50.0, 0.0, 0.0),
            bw!("Filtro azul", 0.0, 0.0, 0.0, 110.0, 110.0, 110.0),
            bw!("Infrarrojo", 60.0, 190.0, 240.0, 100.0, -60.0, 20.0),
            bw!("Contraste alto", 90.0, 120.0, 10.0, 40.0, -30.0, 100.0),
        ],
        "bokeh" => &[
            bokeh!("Círculos", 0.0, 30.0, 35.0),
            bokeh!("Hexágonos", 1.0, 15.0, 55.0),
            bokeh!("Corazones", 3.0, 35.0, 20.0, ("Tamaño", 55.0)),
            bokeh!("Estrellas", 4.0, 25.0, 30.0),
            bokeh!("Burbujas", 5.0, 20.0, 40.0),
        ],
        "flare" => &[
            flare!("Sol", 2.0, 60.0, 60.0, 45.0, 0xFFECC8),
            flare!("Cinematográfico", 3.0, 80.0, 35.0, 30.0, 0xD2E1FF, ("Arcoíris", 55.0)),
            flare!("Estrella", 1.0, 45.0, 20.0, 15.0, 0xFFFFFF, ("Tamaño", 25.0)),
            flare!("Atardecer", 2.0, 50.0, 70.0, 60.0, 0xFFAA6E),
        ],
        "dust" => &[
            dust!("Polvo fino", 75.0, 20.0, 25.0, 60.0),
            dust!("Partículas grandes", 30.0, 70.0, 65.0, 75.0),
            dust!("Nieve", 65.0, 45.0, 55.0, 85.0, ("Color", WHITE)),
            dust!("Luciérnagas", 25.0, 40.0, 45.0, 90.0, ("Color", 0xC8FF78 as f64)),
        ],
        "halftoneprint" => &[
            ("Color", &[("Tinta", 0.0), ("Papel", WHITE)]),
            ("Imprenta", &[("Tinta", 1.0), ("Papel", WHITE)]),
            ("Periódico", &[("Tinta", 2.0), ("Papel", 0xECE6D6 as f64), ("Ganancia de punto", 25.0)]),
        ],
        "stretch" => &[
            ("Ensanchar el centro", &[("Horizontal", 160.0), ("Vertical", 100.0)]),
            ("Alargar el centro", &[("Horizontal", 100.0), ("Vertical", 160.0)]),
            ("Adelgazar el centro", &[("Horizontal", 65.0), ("Vertical", 100.0)]),
            ("Alargar piernas", &[("Guía superior", 55.0), ("Guía inferior", 80.0), ("Horizontal", 100.0), ("Vertical", 130.0), ("Transición", 40.0)]),
        ],
        "caption" => &[
            ("Meme: franja blanca arriba", &[("Posición", 0.0), ("Tamaño del texto", 7.0), ("Letra", 0.0), ("Negrita", 1.0), ("Color del texto", 0.0), ("Color de la franja", WHITE), ("Contorno", 0.0)]),
            ("Franja negra abajo", &[("Posición", 1.0), ("Tamaño del texto", 6.0), ("Letra", 0.0), ("Negrita", 1.0), ("Color del texto", WHITE), ("Color de la franja", 0.0), ("Contorno", 0.0)]),
            ("Texto clásico sobre la imagen", &[("Posición", 2.0), ("Tamaño del texto", 9.0), ("Letra", 1.0), ("Negrita", 0.0), ("Color del texto", WHITE), ("Contorno", 1.0), ("Color del contorno", 0.0), ("Grosor del contorno", 7.0)]),
            ("Subtítulo", &[("Posición", 3.0), ("Tamaño del texto", 5.0), ("Letra", 0.0), ("Negrita", 1.0), ("Color del texto", WHITE), ("Contorno", 1.0), ("Color del contorno", 0.0), ("Grosor del contorno", 8.0)]),
        ],
        _ => &[],
    }
}

pub fn apply_preset(spec: &EffectSpec, preset: &Preset, values: &mut [f64]) {
    for (label, value) in preset.1 {
        if let Some(i) = spec.params.iter().position(|p| p.label == *label)
            && let Some(slot) = values.get_mut(i)
        {
            *slot = value.clamp(spec.params[i].min, spec.params[i].max);
        }
    }
}

/// Parameter indices in the order the original panel shows them.
pub fn display_order(spec: &EffectSpec) -> Vec<usize> {
    let order: &[&str] = match spec.id {
        "lines" => &["Patrón", "Densidad", "Grosor", "Ángulo", "Desfase", "Relleno", "Color", "Segundo color", "Opacidad", "Fusión"],
        "rings" => &["Forma", "Densidad", "Grosor", "Radio interior", "Radio exterior", "Centro X", "Centro Y", "Relleno", "Color", "Segundo color", "Opacidad", "Fusión"],
        "speed" => &["Estilo", "Cantidad", "Grosor", "Radio interior", "Radio exterior", "Variación", "Semilla", "Centro X", "Centro Y", "Relleno", "Color", "Segundo color", "Opacidad", "Fusión"],
        "gradient" => &["Tipo", "Degradado", "Color inicial", "Color final", "Color central", "Color del centro", "Invertir", "Ángulo", "Escala", "Centro X", "Centro Y", "Opacidad", "Fusión"],
        "bokeh" => &["Cantidad", "Tamaño", "Variación de tamaño", "Forma", "Suavidad del borde", "Borde brillante", "Brillo", "Colores", "Tinte", "Distribución", "Semilla", "Fusión"],
        "flare" => &["Posición X", "Posición Y", "Tamaño", "Brillo", "Rayos", "Largo de los rayos", "Reflejos", "Halo", "Arcoíris", "Color", "Giro", "Fusión"],
        "leak" => &["Estilo", "Origen", "Tamaño", "Intensidad", "Rayas de película", "Semilla", "También del lado opuesto", "Fusión"],
        "beams" => &["Origen X", "Origen Y", "Dirección", "Abertura", "Cantidad de rayos", "Longitud", "Brillo", "Suavidad", "Color", "Variación", "Semilla", "Fusión"],
        "dust" => &["Cantidad", "Tamaño", "Variación", "Desenfoque", "Brillo", "Color", "Semilla", "Fusión"],
        "sparkles" => &["Cantidad", "Tamaño", "Puntas", "Giro", "Brillo", "Colocación", "Color", "Semilla", "Fusión"],
        "spotlight" => &["Posición X", "Posición Y", "Radio", "Suavidad", "Luz", "Oscurecer fuera", "Color"],
        _ => return (0..spec.params.len()).collect(),
    };
    order.iter().filter_map(|l| spec.params.iter().position(|p| p.label == *l)).collect()
}

#[cfg(test)]
mod preset_tests {
    use super::*;

    #[test]
    fn presets_and_orders_name_real_params() {
        for spec in all_effects() {
            assert_eq!(display_order(&spec).len(), spec.params.len(), "{}", spec.id);
            for (name, sets) in presets(spec.id) {
                for (label, _) in *sets {
                    assert!(spec.params.iter().any(|p| p.label == *label), "{} {name} {label}", spec.id);
                }
            }
        }
    }
}

pub fn apply_effect(source: &Pixels, id: &str, values: &[f64], mix: f64) -> Pixels {
    apply_effect_text(source, id, values, mix, "")
}

pub fn apply_effect_text(source: &Pixels, id: &str, values: &[f64], mix: f64, text: &str) -> Pixels {
    let v = |i: usize, d: f64| values.get(i).copied().unwrap_or(d);
    let long = source.width.max(source.height) as f64;
    let out = match id {
        "blur" => box_blur(source, ((v(0, 60.0) / 100.0) * 0.02 * long).max(0.8) as i32),
        "motion" => motion(source, v(0, 50.0), v(1, 0.0), long),
        "pixelate" => crate::fx_match::mosaic(source, v(0, 40.0), long),
        "pixelize" => crate::fx_match::pixelize(source, v(0, 40.0), long),
        "posterize" => posterize(source, v(0, 4.0) as i32),
        "threshold" => threshold(source, v(0, 128.0)),
        "negative" => negative(source),
        "vignette" => crate::fx_match::vignette(source, v(0, 50.0) / 100.0, v(1, 50.0) / 100.0, v(2, 50.0) / 100.0, v(3, 0.0) / 100.0, v(4, 0.0), v(5, 0.0)),
        "bw" => channel_bw(source, values),
        "document" => {
            if values.len() >= 2 {
                crate::fx_match::document(source, v(0, 0.0), v(1, 50.0) / 100.0, v(2, 50.0) / 100.0, v(3, 100.0) / 100.0, v(4, 0.0) >= 0.5)
            } else {
                crate::fx_match::document(source, 0.0, v(0, 50.0) / 100.0, 0.5, 1.0, false)
            }
        }
        "frame" => crate::frame::apply_frame(source, values),
        "lens" => crate::lens::apply_values(source, values),
        "glow" => {
            if values.len() >= 3 {
                crate::fx_match::glow(source, v(0, 55.0) / 100.0, v(1, 45.0) / 100.0, v(2, 80.0) / 100.0, v(3, 16774364.0), v(4, 0.0), v(5, 0.0))
            } else {
                crate::fx_match::glow(source, 0.55, 0.45, v(0, 80.0) / 100.0, 16774364.0, 0.0, 0.0)
            }
        }
        "spotlight" => {
            if values.len() >= 4 {
                spotlight(source, v(0, 50.0) / 100.0, v(1, 42.0) / 100.0, v(2, 45.0) / 100.0, v(3, 35.0) / 100.0, v(4, 55.0) / 100.0, v(5, 45.0) / 100.0, v(6, 16774354.0))
            } else {
                spotlight(source, 0.5, 0.42, v(0, 45.0) / 100.0, v(1, 35.0) / 100.0, 0.55, 0.45, 16774354.0)
            }
        }
        "gradient" => {
            if values.len() >= 12 {
                let preset = v(11, 1.0).round() as i32;
                let (start, end, mid, mid_c) = if preset >= 1 {
                    gradient_preset(preset)
                } else {
                    (v(1, 16746536.0), v(2, 2646271.0), v(9, 0.0) >= 0.5, v(10, 16777215.0))
                };
                gradient_fill(source, v(0, 0.0), start, end, v(3, 0.0) >= 0.5, v(4, 0.0), v(5, 100.0), v(6, 50.0), v(7, 50.0), v(8, 100.0) / 100.0, mid, mid_c)
            } else if values.len() >= 5 {
                gradient_fill(source, v(0, 0.0), v(1, 16746536.0), v(2, 2646271.0), v(3, 0.0) >= 0.5, v(4, 0.0), v(5, 100.0), v(6, 50.0), v(7, 50.0), v(8, 100.0) / 100.0, v(9, 0.0) >= 0.5, v(10, 16777215.0))
            } else {
                gradient_fill(source, 0.0, 16746536.0, 2646271.0, false, v(0, 0.0), 100.0, 50.0, 50.0, v(1, 100.0) / 100.0, false, 16777215.0)
            }
        }
        "edgeline" => crate::fx_match::edgeline(source, v(0, 25.0), v(1, 12.0), v(2, 0.0), v(3, 0.0), v(4, 16777215.0), v(5, 100.0) / 100.0),
        "lines" => crate::fx_match::lines(source, v(0, 50.0), v(1, 25.0), v(2, 2.0), v(3, 45.0), v(4, 80.0) / 100.0, v(5, 16777215.0), v(6, 0.0), v(7, 0.0), v(8, 2646271.0)),
        "rings" => {
            if values.len() >= 3 {
                crate::fx_match::rings(source, v(0, 0.0), v(1, 50.0), v(2, 25.0), v(3, 30.0), v(4, 100.0), v(5, 50.0), v(6, 50.0), v(7, 16777215.0), v(8, 80.0) / 100.0, v(9, 0.0), v(10, 2646271.0))
            } else {
                crate::fx_match::rings(source, 0.0, v(0, 50.0), 25.0, 30.0, 100.0, 50.0, 50.0, 16777215.0, 0.8, 0.0, 2646271.0)
            }
        }
        "speed" => {
            if values.len() >= 2 {
                crate::fx_match::speed(source, v(0, 1.0), v(1, 70.0), v(2, 45.0), v(3, 30.0), v(4, 100.0), v(5, 50.0), v(6, 50.0), v(7, 16777215.0), v(8, 90.0) / 100.0, v(9, 60.0) / 100.0, v(10, 7.0), v(11, 0.0), v(12, 2646271.0))
            } else {
                crate::fx_match::speed(source, 1.0, v(0, 70.0), 45.0, 30.0, 100.0, 50.0, 50.0, 16777215.0, 0.9, 0.6, 7.0, 0.0, 2646271.0)
            }
        }
        "pattern" => {
            if values.len() >= 4 {
                crate::fx_match::pattern(source, v(0, 0.0), v(1, 1973790.0), v(2, 16777215.0), v(3, 100.0), v(4, 0.0), v(5, 0.0), v(6, 0.0), v(7, 50.0) / 100.0)
            } else {
                crate::fx_match::pattern(source, 0.0, 1973790.0, 16777215.0, v(0, 100.0), 0.0, 0.0, 0.0, v(1, 50.0) / 100.0)
            }
        }
        "halftoneprint" => crate::fx_match::halftone_print(source, v(0, 80.0), v(1, 0.0), v(2, 0.0), v(3, 0.0), v(4, 0.0), v(5, 16777215.0)),
        "bokeh" => crate::fx_match::bokeh(source, v(0, 45.0) / 100.0, v(1, 40.0) / 100.0, v(2, 60.0) / 100.0, v(3, 0.0), v(4, 30.0) / 100.0, v(5, 70.0) / 100.0, v(6, 0.0), v(7, 35.0) / 100.0, v(8, 0.0), v(9, 16768426.0), v(10, 4.0)),
        "flare" => crate::fx_match::flare(source, v(0, 72.0) / 100.0, v(1, 28.0) / 100.0, v(2, 75.0) / 100.0, v(3, 50.0) / 100.0, v(4, 2.0), v(5, 55.0) / 100.0, v(6, 60.0) / 100.0, v(7, 50.0) / 100.0, v(8, 16774600.0), v(9, 40.0) / 100.0, v(10, 0.0)),
        "leak" => {
            if values.len() >= 4 {
                crate::fx_match::leak(source, v(0, 0.0), v(1, 215.0), v(2, 55.0) / 100.0, v(3, 75.0) / 100.0, v(4, 35.0) / 100.0, v(5, 0.0) >= 0.5, v(6, 3.0))
            } else {
                crate::fx_match::leak(source, 0.0, 215.0, 0.55, v(0, 75.0) / 100.0, 0.35, false, 3.0)
            }
        }
        "beams" => {
            if values.len() >= 3 {
                crate::fx_match::beams(source, v(0, 18.0) / 100.0, v(1, 4.0) / 100.0, v(2, 65.0) / 100.0, v(3, 52.0), v(4, 70.0), v(5, 9.0), v(6, 70.0) / 100.0, v(7, 55.0) / 100.0, v(8, 16774344.0), v(9, 60.0) / 100.0, v(10, 6.0))
            } else {
                crate::fx_match::beams(source, 0.18, 0.04, v(0, 65.0) / 100.0, 52.0, 70.0, 9.0, 0.70, 0.55, 16774344.0, 0.6, 6.0)
            }
        }
        "dust" => crate::fx_match::dust(source, v(0, 50.0) / 100.0, v(1, 35.0) / 100.0, v(2, 70.0) / 100.0, v(3, 16774364.0), v(4, 60.0) / 100.0, v(5, 40.0) / 100.0, v(6, 9.0)),
        "sparkles" => crate::fx_match::sparkles(source, v(0, 22.0), v(1, 45.0) / 100.0, v(2, 0.0), v(3, 80.0) / 100.0, v(4, 16775406.0), v(5, 0.0), v(6, 1.0), v(7, 2.0)),
        "perspective" => crate::fx_match::perspective(source, v(0, 35.0), v(1, 0.0), v(2, 0.0) >= 0.5, v(3, 0.0) >= 0.5, v(4, 16777215.0)),
        "grain" => grain(source, v(0, 40.0) / 100.0, v(1, 0.0), v(2, 1.0) as i32, v(3, 0.0) >= 0.5),
        "fisheye" => fisheye(source, v(0, 40.0) / 100.0, v(1, 0.0), v(2, 0.0)),
        "median" => median(source, v(0, 1.0) as i32),
        "edges" => edges(source, v(0, 50.0) / 100.0, v(1, 0.0) >= 0.5),
        "emboss" => emboss(source, v(0, 50.0) / 100.0, v(1, 135.0), v(2, 0.0) / 100.0),
        "denoise" => denoise(source, v(0, 50.0) / 100.0, v(1, 60.0) / 100.0),
        "zoom" => zoom_blur(source, v(0, 60.0) / 100.0, v(1, 0.0) / 100.0, v(2, 0.0) / 100.0),
        "spin" => spin_blur(source, v(0, 60.0) / 100.0, v(1, 0.0) / 100.0, v(2, 0.0) / 100.0),
        "swirl" => crate::fx_match::swirl(source, v(0, 180.0), v(1, 70.0) / 100.0, v(2, 0.0), v(3, 0.0)),
        "wave" => wave(source, v(0, 40.0) / 100.0, v(1, 30.0), v(2, 0.0)),
        "frosted" => crate::fx_match::frosted(source, v(0, 55.0) / 100.0, long),
        "crystallize" => crate::fx_match::crystallize(source, v(0, 40.0), long),
        "halftone" => crate::fx_match::halftone(source, v(0, 35.0), v(1, 45.0), v(2, 0.0) >= 0.5),
        "sketch" => sketch(source, v(0, 30.0) / 100.0, v(1, 0.0) / 100.0),
        "dehaze" => dehaze(source, v(0, 50.0) / 100.0, v(1, 0.0) / 100.0, v(2, 40.0) / 100.0, v(3, 0.0) >= 0.5),
        "chromatic" => chromatic(source, v(0, 60.0) / 100.0, v(1, 0.0) / 100.0, v(2, 0.0), v(3, 0.0)),
        "cellophane" => cellophane(source, v(0, 50.0) / 100.0, v(1, 0.0)),
        "stretch" => crate::stretch::stretch(source, values),
        "caption" => {
            if values.len() >= 4 {
                if text.trim().is_empty() { source.clone() } else { caption_with(source, values, text) }
            } else if text.trim().is_empty() {
                source.clone()
            } else {
                caption(source, v(0, 32.0), text)
            }
        }
        _ => source.clone(),
    };
    let fused = if let Some(spec) = all_effects().into_iter().find(|e| e.id == id) {
        if spec.params.last().map(|p| p.label) == Some("Fusión") {
            let mode = values
                .get(spec.params.len() - 1)
                .copied()
                .unwrap_or(spec.params.last().map(|p| p.def).unwrap_or(0.0));
            crate::blend::blend_images(source, &out, mode)
        } else {
            out
        }
    } else {
        out
    };
    mix_images(source, fused, mix)
}

fn mix_images(a: &Pixels, b: Pixels, mix: f64) -> Pixels {
    if mix >= 0.999 || a.width != b.width || a.height != b.height {
        return b;
    }
    let mix = mix.clamp(0.0, 1.0);
    let mut out = a.clone();
    out.par_pixels(|i, px| {
        for c in 0..3 {
            px[c] = to_byte(
                a.rgba[i + c] as f64 / 255.0 * (1.0 - mix) + b.rgba[i + c] as f64 / 255.0 * mix,
            );
        }
    });
    out
}

fn motion(src: &Pixels, amount: f64, angle: f64, long: f64) -> Pixels {
    if amount <= 0.0 {
        return src.clone();
    }
    let dist = (amount / 100.0 * 0.06 * long).max(2.0);
    let rad = angle.to_radians();
    let (ca, sa) = (rad.cos(), rad.sin());
    let taps = (dist as i32 + 1).clamp(3, 96);
    let offsets: Vec<(f64, f64)> = (0..taps)
        .map(|k| {
            let t = (k as f64 / (taps - 1) as f64 - 0.5) * dist;
            (t * ca, t * sa)
        })
        .collect();
    let mut out = Pixels::blank(src.width, src.height);
    out.par_rows(|y, row| {
        let lines: Vec<&[u8]> = offsets
            .iter()
            .map(|&(_, dy)| {
                let yy = (y as f64 + dy).round().clamp(0.0, src.height as f64 - 1.0) as usize;
                &src.rgba[yy * row.len()..(yy + 1) * row.len()]
            })
            .collect();
        for x in 0..src.width {
            let mut acc = [0u32; 4];
            for (&(dx, _), line) in offsets.iter().zip(&lines) {
                let xx = (x as f64 + dx).round().clamp(0.0, src.width as f64 - 1.0) as usize * 4;
                for c in 0..4 {
                    acc[c] += line[xx + c] as u32;
                }
            }
            for c in 0..4 {
                row[x as usize * 4 + c] = (acc[c] / taps as u32) as u8;
            }
        }
    });
    out
}

fn pixelate(src: &Pixels, amount: f64, long: f64) -> Pixels {
    let cell = ((amount / 100.0) * 0.04 * long).max(2.0) as u32;
    let mut out = src.clone();
    let mut y = 0;
    while y < src.height {
        let mut x = 0;
        while x < src.width {
            let p = src.pixel(x, y);
            for yy in y..(y + cell).min(src.height) {
                for xx in x..(x + cell).min(src.width) {
                    let i = ((yy * src.width + xx) * 4) as usize;
                    out.rgba[i..i + 4].copy_from_slice(&p);
                }
            }
            x += cell;
        }
        y += cell;
    }
    out
}

fn posterize(src: &Pixels, levels: i32) -> Pixels {
    let levels = levels.clamp(2, 16) as f64;
    let mut out = src.clone();
    for px in out.rgba.chunks_exact_mut(4) {
        for c in 0..3 {
            let v = px[c] as f64 / 255.0;
            px[c] = to_byte((v * (levels - 1.0)).round() / (levels - 1.0));
        }
    }
    out
}

fn threshold(src: &Pixels, level: f64) -> Pixels {
    let mut out = src.clone();
    for px in out.rgba.chunks_exact_mut(4) {
        let l = luma(px[0] as f64, px[1] as f64, px[2] as f64);
        let v = if l >= level { 255 } else { 0 };
        px[0] = v;
        px[1] = v;
        px[2] = v;
    }
    out
}

fn negative(src: &Pixels) -> Pixels {
    let mut out = src.clone();
    for px in out.rgba.chunks_exact_mut(4) {
        px[0] = 255 - px[0];
        px[1] = 255 - px[1];
        px[2] = 255 - px[2];
    }
    out
}

fn vignette(src: &Pixels, amount: f64, size: f64, softness: f64, roundness: f64, cx_off: f64, cy_off: f64) -> Pixels {
    let mut out = src.clone();
    let cx = src.width as f64 * 0.5 * (1.0 + cx_off / 100.0);
    let cy = src.height as f64 * 0.5 * (1.0 + cy_off / 100.0);
    let stretch_x = 1.0 + roundness.max(0.0);
    let stretch_y = 1.0 + (-roundness).max(0.0);
    let max_d = ((cx * stretch_x).hypot(cy * stretch_y)).max(1.0) * (0.45 + size);
    let power = 1.2 + softness * 2.4;
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let dx = (x as f64 - cx) * stretch_x;
            let dy = (y as f64 - cy) * stretch_y;
            let d = (dx.hypot(dy) / max_d).clamp(0.0, 1.0);
            let m = d.powf(power);
            let i = ((y * src.width + x) * 4) as usize;
            let o = x as usize * 4;
            for c in 0..3 {
                let v = src.rgba[i + c] as f64 / 255.0;
                let n = if amount >= 0.0 { v * (1.0 - amount * m) } else { v + (1.0 - v) * (-amount) * m };
                row[o + c] = to_byte(n);
            }
        }
    });
    out
}

fn grain(src: &Pixels, amount: f64, size: f64, kind: i32, mono: bool) -> Pixels {
    let mut op = AdjustOp::default();
    op.grain = amount * (0.7 + size / 200.0);
    op.grain_type = kind.clamp(0, 3);
    op.grain_mono = mono;
    apply_adjust(src, &op)
}

fn fisheye(src: &Pixels, amount: f64, cx_off: f64, cy_off: f64) -> Pixels {
    if amount.abs() < 1e-6 {
        return src.clone();
    }
    let cx = (src.width as f64 - 1.0) * 0.5 * (1.0 + cx_off / 100.0);
    let cy = (src.height as f64 - 1.0) * 0.5 * (1.0 + cy_off / 100.0);
    let radius = cx
        .hypot(cy)
        .max((src.width as f64 - 1.0 - cx).hypot(cy))
        .max(cx.hypot(src.height as f64 - 1.0 - cy))
        .max((src.width as f64 - 1.0 - cx).hypot(src.height as f64 - 1.0 - cy))
        .max(1.0);
    let exponent = if amount >= 0.0 { 1.0 + 1.5 * amount } else { 1.0 / (1.0 + 1.5 * -amount) };
    let mut out = src.clone();
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let dx = x as f64 - cx;
            let dy = y as f64 - cy;
            let r = (dx * dx + dy * dy).sqrt();
            let (sx, sy) = if r < 1e-9 {
                (x, y)
            } else {
                let from = radius * (r / radius).min(1.5).powf(exponent);
                (
                    (cx + dx * (from / r)).round().clamp(0.0, src.width as f64 - 1.0) as u32,
                    (cy + dy * (from / r)).round().clamp(0.0, src.height as f64 - 1.0) as u32,
                )
            };
            let p = src.pixel(sx, sy);
            let o = x as usize * 4;
            row[o..o + 4].copy_from_slice(&p);
        }
    });
    out
}

fn denoise(src: &Pixels, luma_amt: f64, color_amt: f64) -> Pixels {
    let radius = (luma_amt * 2.0) as i32 + 1;
    let cleaned = median(src, radius);
    if color_amt >= 0.55 {
        return cleaned;
    }
    let mut out = src.clone();
    out.par_pixels(|i, px| {
        let y0 = luma(src.rgba[i] as f64, src.rgba[i + 1] as f64, src.rgba[i + 2] as f64);
        let y1 = luma(cleaned.rgba[i] as f64, cleaned.rgba[i + 1] as f64, cleaned.rgba[i + 2] as f64);
        let dy = (y1 - y0) * luma_amt.max(0.2);
        for c in 0..3 {
            let chroma = src.rgba[i + c] as f64 - y0;
            let mixed = chroma * (1.0 - color_amt) + (cleaned.rgba[i + c] as f64 - y1) * color_amt;
            px[c] = (y0 + dy + mixed).clamp(0.0, 255.0) as u8;
        }
    });
    out
}

fn median(src: &Pixels, radius: i32) -> Pixels {
    let r = radius.clamp(1, 2);
    let n = ((2 * r + 1) * (2 * r + 1)) as usize;
    let mut out = src.clone();
    out.par_rows(|y, row| {
        let mut ch = [[0u8; 25]; 3];
        for x in 0..src.width as i32 {
            let mut k = 0;
            for dy in -r..=r {
                for dx in -r..=r {
                    let xx = (x + dx).clamp(0, src.width as i32 - 1) as u32;
                    let yy = (y as i32 + dy).clamp(0, src.height as i32 - 1) as u32;
                    let p = src.pixel(xx, yy);
                    for c in 0..3 {
                        ch[c][k] = p[c];
                    }
                    k += 1;
                }
            }
            for c in 0..3 {
                row[x as usize * 4 + c] = *ch[c][..n].select_nth_unstable(n / 2).1;
            }
        }
    });
    out
}

fn edges(src: &Pixels, amount: f64, light: bool) -> Pixels {
    let mut out = src.clone();
    out.par_rows(|y, row| {
        if y == 0 || y + 1 >= src.height {
            return;
        }
        for x in 1..src.width.saturating_sub(1) {
            let gx = luma_at(src, x + 1, y) - luma_at(src, x - 1, y);
            let gy = luma_at(src, x, y + 1) - luma_at(src, x, y - 1);
            let mag = ((gx * gx + gy * gy).sqrt() * amount * 4.0).clamp(0.0, 255.0) as u8;
            let v = if light { 255 - mag } else { mag };
            let o = x as usize * 4;
            row[o] = v;
            row[o + 1] = v;
            row[o + 2] = v;
        }
    });
    out
}

fn luma_at(src: &Pixels, x: u32, y: u32) -> f64 {
    let p = src.pixel(x, y);
    luma(p[0] as f64, p[1] as f64, p[2] as f64)
}

fn emboss(src: &Pixels, depth: f64, angle: f64, color: f64) -> Pixels {
    let mut out = src.clone();
    let rad = angle.to_radians();
    let dx = rad.cos().round() as i32;
    let dy = rad.sin().round() as i32;
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let sx = (x as i32 - dx).clamp(0, src.width as i32 - 1) as u32;
            let sy = (y as i32 - dy).clamp(0, src.height as i32 - 1) as u32;
            let a = luma_at(src, sx, sy);
            let b = luma_at(src, x, y);
            let v = (128.0 + (b - a) * depth * 2.0).clamp(0.0, 255.0);
            let p = src.pixel(x, y);
            let o = x as usize * 4;
            for c in 0..3 {
                row[o + c] = (v * (1.0 - color) + p[c] as f64 * color).clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}

fn glow(src: &Pixels, threshold: f64, radius: f64, amount: f64, color: f64) -> Pixels {
    let blurred = box_blur(src, (radius * 10.0) as i32 + 1);
    let mut out = src.clone();
    let cut = threshold * 255.0;
    let tint = unpack_rgb(color);
    out.par_pixels(|i, px| {
        let bright = luma(blurred.rgba[i] as f64, blurred.rgba[i + 1] as f64, blurred.rgba[i + 2] as f64);
        let lift = ((bright - cut).max(0.0) / (255.0 - cut).max(1.0)) * amount;
        for c in 0..3 {
            let a = src.rgba[i + c] as f64;
            px[c] = (a + (tint[c] as f64 - a) * lift).clamp(0.0, 255.0) as u8;
        }
    });
    out
}

fn spotlight(src: &Pixels, px: f64, py: f64, radius: f64, light: f64, softness: f64, darken: f64, color: f64) -> Pixels {
    let mut out = src.clone();
    let cx = src.width as f64 * px.clamp(0.0, 1.0);
    let cy = src.height as f64 * py.clamp(0.0, 1.0);
    let max_r = (src.width.max(src.height) as f64) * (0.2 + radius);
    let fall = 0.35 + softness.clamp(0.0, 1.0) * 1.3;
    let shade = 0.2 + darken.clamp(0.0, 1.0) * 0.7;
    let tint = unpack_rgb(color);
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let d = ((x as f64 - cx).hypot(y as f64 - cy) / max_r).clamp(0.0, 1.0);
            let m = (1.0 - d).powf(fall);
            let i = ((y * src.width + x) * 4) as usize;
            let o = x as usize * 4;
            for c in 0..3 {
                let v = src.rgba[i + c] as f64 / 255.0;
                let lit = v * (1.0 - shade * (1.0 - m)) + light * 0.25 * m * (tint[c] as f64 / 255.0);
                row[o + c] = to_byte(lit);
            }
        }
    });
    out
}

fn gradient_fill(src: &Pixels, kind: f64, start: f64, end: f64, invert: bool, angle: f64, scale: f64, cx: f64, cy: f64, opacity: f64, mid: bool, mid_c: f64) -> Pixels {
    let mut out = src.clone();
    let rad = angle.to_radians();
    let (ca, sa) = (rad.cos(), rad.sin());
    let a = unpack_rgb(if invert { end } else { start });
    let b = unpack_rgb(if invert { start } else { end });
    let m = unpack_rgb(mid_c);
    let ox = src.width as f64 * cx / 100.0;
    let oy = src.height as f64 * cy / 100.0;
    let reach = (src.width.max(src.height) as f64) * (scale / 100.0).max(0.05);
    let mode = kind.round().clamp(0.0, 5.0) as i32;
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let dx = x as f64 - ox;
            let dy = y as f64 - oy;
            let t = match mode {
                1 => (dx.hypot(dy) / reach).clamp(0.0, 1.0),
                2 => ((dy.atan2(dx) + rad) / std::f64::consts::TAU + 1.0).fract(),
                3 => ((dx.abs() + dy.abs()) / reach).clamp(0.0, 1.0),
                4 => {
                    let u = ((dx * ca + dy * sa) / reach + 0.5).clamp(0.0, 1.0);
                    if u < 0.5 { u * 2.0 } else { (1.0 - u) * 2.0 }
                }
                5 => (dx.abs().max(dy.abs()) / reach).clamp(0.0, 1.0),
                _ => ((dx * ca + dy * sa) / reach + 0.5).clamp(0.0, 1.0),
            };
            let i = ((y * src.width + x) * 4) as usize;
            let o = x as usize * 4;
            for c in 0..3 {
                let g = if mid {
                    if t < 0.5 {
                        a[c] as f64 * (1.0 - t * 2.0) + m[c] as f64 * (t * 2.0)
                    } else {
                        m[c] as f64 * (1.0 - (t - 0.5) * 2.0) + b[c] as f64 * ((t - 0.5) * 2.0)
                    }
                } else {
                    a[c] as f64 * (1.0 - t) + b[c] as f64 * t
                };
                row[o + c] = ((src.rgba[i + c] as f64) * (1.0 - opacity) + g * opacity) as u8;
            }
        }
    });
    out
}

fn edgeline(src: &Pixels, thickness: f64, margin: f64, roundness: f64, style: f64, color: f64, opacity: f64) -> Pixels {
    let mut out = src.clone();
    let t = ((src.width.min(src.height) as f64) * thickness / 400.0).max(1.0) as u32;
    let m = ((src.width.min(src.height) as f64) * margin / 200.0) as u32;
    let ink = unpack_rgb(color);
    let mix = opacity.clamp(0.0, 1.0);
    let kind = style.round().clamp(0.0, 4.0) as i32;
    let radius = (src.width.min(src.height) as f64 * roundness / 200.0) as i32;
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let inside = x >= m && y >= m && x + m < src.width && y + m < src.height;
            if !inside {
                continue;
            }
            let left = x - m;
            let top = y - m;
            let right = src.width - m - 1 - x;
            let bottom = src.height - m - 1 - y;
            let edge = left.min(top).min(right).min(bottom);
            let mut border = edge < t;
            if radius > 0 {
                let cx = if left < radius as u32 { m as i32 + radius } else if right < radius as u32 { src.width as i32 - m as i32 - radius - 1 } else { x as i32 };
                let cy = if top < radius as u32 { m as i32 + radius } else if bottom < radius as u32 { src.height as i32 - m as i32 - radius - 1 } else { y as i32 };
                if (x as i32 - cx).abs() > 0 || (y as i32 - cy).abs() > 0 {
                    let d = ((x as i32 - cx) as f64).hypot((y as i32 - cy) as f64);
                    if left < radius as u32 && top < radius as u32 || right < radius as u32 && top < radius as u32 || left < radius as u32 && bottom < radius as u32 || right < radius as u32 && bottom < radius as u32 {
                        border = d >= (radius as f64 - t as f64) && d <= radius as f64;
                    }
                }
            }
            if !border {
                continue;
            }
            let dash = match kind {
                1 => (x + y) % 12 < 7,
                2 => (x + y) % 8 < 2,
                3 => (x + y) % 16 < 10 || (x + y) % 16 == 13,
                4 => edge < t / 2 || edge + 2 >= t,
                _ => true,
            };
            if dash {
                let i = ((y * src.width + x) * 4) as usize;
            let o = x as usize * 4;
                for c in 0..3 {
                    row[o + c] = (src.rgba[i + c] as f64 * (1.0 - mix) + ink[c] as f64 * mix).round() as u8;
                }
            }
        }
    });
    out
}

fn sample(src: &Pixels, x: f64, y: f64) -> [u8; 4] {
    let xx = x.round().clamp(0.0, src.width.saturating_sub(1) as f64) as u32;
    let yy = y.round().clamp(0.0, src.height.saturating_sub(1) as f64) as u32;
    src.pixel(xx, yy)
}

fn put(out: &mut Pixels, x: u32, y: u32, p: [u8; 4]) {
    let i = ((y * out.width + x) * 4) as usize;
    out.rgba[i..i + 4].copy_from_slice(&p);
}

fn put_row(row: &mut [u8], x: u32, p: [u8; 4]) {
    let i = x as usize * 4;
    row[i..i + 4].copy_from_slice(&p);
}

fn zoom_blur(src: &Pixels, amount: f64, cx: f64, cy: f64) -> Pixels {
    let mut out = src.clone();
    let ox = (src.width as f64 - 1.0) * (0.5 + cx * 0.5);
    let oy = (src.height as f64 - 1.0) * (0.5 + cy * 0.5);
    let steps = (amount * 12.0).round().max(1.0) as i32;
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let mut acc = [0u32; 4];
            for s in 0..=steps {
                let t = 1.0 - amount * 0.35 * (s as f64 / steps as f64);
                let p = sample(src, ox + (x as f64 - ox) * t, oy + (y as f64 - oy) * t);
                for c in 0..4 {
                    acc[c] += p[c] as u32;
                }
            }
            let n = (steps + 1) as u32;
            put_row(row, x, [(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8, (acc[3] / n) as u8]);
        }
    });
    out
}

fn spin_blur(src: &Pixels, amount: f64, cx: f64, cy: f64) -> Pixels {
    let mut out = src.clone();
    let ox = (src.width as f64 - 1.0) * (0.5 + cx * 0.5);
    let oy = (src.height as f64 - 1.0) * (0.5 + cy * 0.5);
    let steps = (amount * 10.0).round().max(1.0) as i32;
    let span = amount * 0.35;
    let turns: Vec<(f64, f64)> = (-steps..=steps).map(|s| (span * (s as f64 / steps as f64)).sin_cos()).collect();
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let dx = x as f64 - ox;
            let dy = y as f64 - oy;
            let mut acc = [0u32; 4];
            for &(sa, ca) in &turns {
                let p = sample(src, ox + dx * ca - dy * sa, oy + dx * sa + dy * ca);
                for c in 0..4 {
                    acc[c] += p[c] as u32;
                }
            }
            let n = (steps * 2 + 1) as u32;
            put_row(row, x, [(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8, (acc[3] / n) as u8]);
        }
    });
    out
}

fn swirl(src: &Pixels, angle: f64, radius: f64) -> Pixels {
    let mut out = src.clone();
    let ox = (src.width as f64 - 1.0) * 0.5;
    let oy = (src.height as f64 - 1.0) * 0.5;
    let max_r = (ox.hypot(oy) * radius).max(1.0);
    let rad = angle.to_radians();
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let dx = x as f64 - ox;
            let dy = y as f64 - oy;
            let r = dx.hypot(dy);
            let t = (1.0 - (r / max_r).min(1.0)).powi(2);
            let a = rad * t;
            let (sa, ca) = a.sin_cos();
            put_row(row, x, sample(src, ox + dx * ca - dy * sa, oy + dx * sa + dy * ca));
        }
    });
    out
}

fn wave(src: &Pixels, amp: f64, length: f64, dir: f64) -> Pixels {
    let mut out = src.clone();
    let wavelength = (length.max(5.0) / 100.0) * src.width.max(src.height) as f64;
    let a = amp * 0.04 * src.width.max(src.height) as f64;
    let horiz = dir.abs() < 45.0;
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let (sx, sy) = if horiz {
                (x as f64, y as f64 + a * (x as f64 / wavelength * std::f64::consts::TAU).sin())
            } else {
                (x as f64 + a * (y as f64 / wavelength * std::f64::consts::TAU).sin(), y as f64)
            };
            put_row(row, x, sample(src, sx, sy));
        }
    });
    out
}

fn frosted(src: &Pixels, amount: f64) -> Pixels {
    let mut out = src.clone();
    let span = (amount * 8.0).round().max(1.0) as i32;
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let h = (x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263)) as i32;
            let dx = (h % (span * 2 + 1)) - span;
            let dy = ((h / 7) % (span * 2 + 1)) - span;
            put_row(row, x, sample(src, x as f64 + dx as f64, y as f64 + dy as f64));
        }
    });
    out
}

fn crystallize(src: &Pixels, size: f64, long: f64) -> Pixels {
    let cell = ((size / 100.0) * 0.06 * long).max(2.0) as u32;
    let mut out = src.clone();
    let mut y = 0;
    while y < src.height {
        let mut x = 0;
        while x < src.width {
            let p = src.pixel(x.min(src.width - 1), y.min(src.height - 1));
            for yy in y..(y + cell).min(src.height) {
                for xx in x..(x + cell).min(src.width) {
                    put(&mut out, xx, yy, p);
                }
            }
            x += cell;
        }
        y += cell;
    }
    out
}

fn halftone(src: &Pixels, size: f64, angle: f64, color: bool) -> Pixels {
    let cell = ((size / 100.0) * 12.0).max(2.0) as u32;
    let mut out = Pixels::blank(src.width, src.height);
    for px in out.rgba.chunks_exact_mut(4) {
        px[0] = 255;
        px[1] = 255;
        px[2] = 255;
        px[3] = 255;
    }
    let rad = angle.to_radians();
    let (sa, ca) = rad.sin_cos();
    let mut y = 0;
    while y < src.height {
        let mut x = 0;
        while x < src.width {
            let rx = (x as f64 * ca - y as f64 * sa).round() as i32;
            let ry = (x as f64 * sa + y as f64 * ca).round() as i32;
            let sx = rx.clamp(0, src.width as i32 - 1) as u32;
            let sy = ry.clamp(0, src.height as i32 - 1) as u32;
            let p = src.pixel(sx.min(src.width - 1), sy.min(src.height - 1));
            let dark = 1.0 - luma(p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0);
            let r = (dark * cell as f64 * 0.5).round() as i32;
            let cx = (x + cell / 2) as i32;
            let cy = (y + cell / 2) as i32;
            let ink = if color { [p[0], p[1], p[2], 255] } else { [20, 20, 20, 255] };
            for yy in (cy - r)..=(cy + r) {
                for xx in (cx - r)..=(cx + r) {
                    if xx < 0 || yy < 0 || xx >= src.width as i32 || yy >= src.height as i32 {
                        continue;
                    }
                    if (xx - cx) * (xx - cx) + (yy - cy) * (yy - cy) <= r * r {
                        put(&mut out, xx as u32, yy as u32, ink);
                    }
                }
            }
            x += cell;
        }
        y += cell;
    }
    out
}

fn sketch(src: &Pixels, amount: f64, color: f64) -> Pixels {
    let edges = edges(src, amount.max(0.2), true);
    let mut out = edges;
    for (i, px) in out.rgba.chunks_exact_mut(4).enumerate() {
        let g = 255 - ((255 - px[0] as u16) as f64 * (0.4 + amount)) as u8;
        let src_px = [
            src.rgba[i * 4],
            src.rgba[i * 4 + 1],
            src.rgba[i * 4 + 2],
        ];
        px[0] = (g as f64 * (1.0 - color) + src_px[0] as f64 * color) as u8;
        px[1] = (g as f64 * (1.0 - color) + src_px[1] as f64 * color) as u8;
        px[2] = (g as f64 * (1.0 - color) + src_px[2] as f64 * color) as u8;
    }
    out
}

fn dehaze(src: &Pixels, amount: f64, shadows: f64, zone: f64, white_light: bool) -> Pixels {
    let mut op = AdjustOp::default();
    op.contrast = amount * 0.45;
    op.highlights = -amount * 0.15;
    op.saturation = amount * 0.2;
    op.shadows = shadows * (0.4 + zone);
    if white_light {
        op.temperature = 0.0;
    }
    apply_adjust(src, &op)
}

fn chromatic(src: &Pixels, red: f64, blue: f64, cx: f64, cy: f64) -> Pixels {
    let mut out = src.clone();
    let ox = (src.width as f64 - 1.0) * (0.5 + cx / 200.0);
    let oy = (src.height as f64 - 1.0) * (0.5 + cy / 200.0);
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let dx = x as f64 - ox;
            let dy = y as f64 - oy;
            let r = sample(src, ox + dx * (1.0 + red * 0.02), oy + dy * (1.0 + red * 0.02));
            let b = sample(src, ox + dx * (1.0 + blue * 0.02), oy + dy * (1.0 + blue * 0.02));
            let g = src.pixel(x, y);
            put_row(row, x, [r[0], g[1], b[2], g[3]]);
        }
    });
    out
}

fn cellophane(src: &Pixels, amount: f64, angle: f64) -> Pixels {
    let shift = (amount * 10.0).round() as i32;
    let (sa, ca) = angle.to_radians().sin_cos();
    let mut out = src.clone();
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let xr = (x as i32 + (shift as f64 * ca) as i32).clamp(0, src.width as i32 - 1) as u32;
            let yb = (y as i32 + (shift as f64 * sa) as i32).clamp(0, src.height as i32 - 1) as u32;
            let r = src.pixel(xr, y);
            let b = src.pixel(x, yb);
            let g = src.pixel(x, y);
            put_row(row, x, [r[0], g[1], b[2], g[3]]);
        }
    });
    out
}

fn channel_bw(src: &Pixels, values: &[f64]) -> Pixels {
    let w = |i: usize, d: f64| values.get(i).copied().unwrap_or(d) / 100.0;
    let wr = [w(0, 40.0), w(1, 60.0), w(2, 40.0), w(3, 60.0), w(4, 20.0), w(5, 80.0)];
    let mut out = src.clone();
    for px in out.rgba.chunks_exact_mut(4) {
        let r = px[0] as f64 / 255.0;
        let g = px[1] as f64 / 255.0;
        let b = px[2] as f64 / 255.0;
        let y = (r * wr[0] + ((r + g) * 0.5) * wr[1] + g * wr[2] + ((g + b) * 0.5) * wr[3] + b * wr[4] + ((b + r) * 0.5) * wr[5])
            / wr.iter().sum::<f64>().max(0.01);
        let v = to_byte_u8(y);
        px[0] = v;
        px[1] = v;
        px[2] = v;
    }
    if values.get(6).copied().unwrap_or(0.0) >= 0.5 {
        let tint = unpack_rgb(values.get(7).copied().unwrap_or(9864515.0));
        let force = values.get(8).copied().unwrap_or(100.0) / 100.0;
        for px in out.rgba.chunks_exact_mut(4) {
            for c in 0..3 {
                px[c] = (px[c] as f64 * (1.0 - force) + (px[c] as f64 * tint[c] as f64 / 255.0) * force).round() as u8;
            }
        }
    }
    out
}

fn to_byte_u8(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn document(src: &Pixels, kind: f64, amount: f64, intensity: f64, shadow: f64, keep_color: bool) -> Pixels {
    let mut op = AdjustOp::default();
    op.contrast = 0.15 + amount * 0.35 + intensity * 0.2;
    op.highlights = 0.1 + amount * 0.2;
    op.whites = amount * 0.2;
    op.shadows = (1.0 - shadow) * 0.3;
    let mut out = apply_adjust(src, &op);
    let mode = kind.round() as i32;
    if mode == 1 || (mode == 3 && !keep_color) {
        for px in out.rgba.chunks_exact_mut(4) {
            let y = to_byte_u8(luma(px[0] as f64, px[1] as f64, px[2] as f64) / 255.0);
            px[0] = y;
            px[1] = y;
            px[2] = y;
        }
    }
    if mode == 3 {
        for px in out.rgba.chunks_exact_mut(4) {
            let y = luma(px[0] as f64, px[1] as f64, px[2] as f64);
            let v = if y > 140.0 { 255 } else { 0 };
            px[0] = v;
            px[1] = v;
            px[2] = v;
        }
    }
    out
}

fn unpack_rgb(packed: f64) -> [u8; 3] {
    let c = packed.clamp(0.0, 16_777_215.0) as u32;
    [((c >> 16) & 255) as u8, ((c >> 8) & 255) as u8, (c & 255) as u8]
}

fn fill_ink(fill: f64, color: f64, second: f64, t: f64) -> [u8; 3] {
    let a = unpack_rgb(color);
    let mode = fill.round().clamp(0.0, 2.0) as i32;
    if mode == 0 {
        return a;
    }
    if mode == 2 {
        let h = (t.fract() * 6.0).clamp(0.0, 5.999);
        let i = h.floor() as i32;
        let f = h - i as f64;
        let q = (1.0 - f) * 255.0;
        let p = f * 255.0;
        return match i {
            0 => [255, p as u8, 0],
            1 => [q as u8, 255, 0],
            2 => [0, 255, p as u8],
            3 => [0, q as u8, 255],
            4 => [p as u8, 0, 255],
            _ => [255, 0, q as u8],
        };
    }
    let b = unpack_rgb(second);
    let u = t.clamp(0.0, 1.0);
    [
        (a[0] as f64 * (1.0 - u) + b[0] as f64 * u).round() as u8,
        (a[1] as f64 * (1.0 - u) + b[1] as f64 * u).round() as u8,
        (a[2] as f64 * (1.0 - u) + b[2] as f64 * u).round() as u8,
    ]
}

fn lines(src: &Pixels, density: f64, thickness: f64, pattern: f64, angle: f64, opacity: f64, color: f64, offset: f64, fill: f64, second: f64) -> Pixels {
    let mut out = src.clone();
    let step = ((100.0 - density).max(1.0) * 0.4 + 3.0) as u32;
    let t = (thickness / 100.0 * 4.0).max(1.0) as u32;
    let kind = pattern.round().clamp(0.0, 4.0) as i32;
    let rad = angle.to_radians();
    let (ca, sa) = (rad.cos(), rad.sin());
    let mix = opacity.clamp(0.0, 1.0);
    let shift = ((offset / 100.0) * step as f64) as u32;
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let yy = y + shift;
            let xx = x + shift;
            let on = match kind {
                0 => yy % step < t,
                1 => xx % step < t,
                3 | 4 => {
                    let u = xx as f64 * ca + yy as f64 * sa;
                    (u.abs() as u32) % step < t || (kind == 4 && ((xx as f64 * -sa + yy as f64 * ca).abs() as u32) % step < t)
                }
                _ => yy % step < t || xx % step < t,
            };
            if on {
                let ink = fill_ink(fill, color, second, y as f64 / src.height.max(1) as f64);
                mix_ink(row, src, x, y, ink, mix);
            }
        }
    });
    out
}

fn mix_ink(row: &mut [u8], src: &Pixels, x: u32, y: u32, ink: [u8; 3], mix: f64) {
    let i = ((y * src.width + x) * 4) as usize;
    for c in 0..3 {
        row[x as usize * 4 + c] = (src.rgba[i + c] as f64 * (1.0 - mix) + ink[c] as f64 * mix).round() as u8;
    }
}

fn rings(src: &Pixels, shape: f64, density: f64, thickness: f64, inner: f64, outer: f64, cx: f64, cy: f64, color: f64, opacity: f64, fill: f64, second: f64) -> Pixels {
    let mut out = src.clone();
    let ox = src.width as f64 * cx / 100.0;
    let oy = src.height as f64 * cy / 100.0;
    let max_r = (src.width.max(src.height) as f64) * (outer / 100.0).max(0.05);
    let min_r = max_r * (inner / 100.0).clamp(0.0, 0.95);
    let step = ((100.0 - density).max(1.0) * 0.35 + 3.0).max(2.0);
    let t = (thickness / 100.0 * step * 0.45).max(1.0);
    let mix = opacity.clamp(0.0, 1.0);
    let kind = shape.round().clamp(0.0, 3.0) as i32;
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let dx = x as f64 - ox;
            let dy = y as f64 - oy;
            let r = match kind {
                1 => dx.abs().max(dy.abs()),
                2 => dx.abs() + dy.abs(),
                3 => dx.abs() * 0.866 + dy.abs() * 0.5,
                _ => dx.hypot(dy),
            };
            if r < min_r || r > max_r {
                continue;
            }
            if (r - min_r) % step < t {
                let ink = fill_ink(fill, color, second, (r - min_r) / (max_r - min_r).max(1.0));
                mix_ink(row, src, x, y, ink, mix);
            }
        }
    });
    out
}

fn speed(src: &Pixels, style: f64, amount: f64, thickness: f64, inner: f64, outer: f64, cx: f64, cy: f64, color: f64, opacity: f64, variation: f64, seed: f64, fill: f64, second: f64) -> Pixels {
    let mut out = src.clone();
    let ox = src.width as f64 * cx / 100.0;
    let oy = src.height as f64 * cy / 100.0;
    let max_r = src.width.max(src.height) as f64 * (outer / 100.0).max(0.05);
    let min_r = max_r * (inner / 100.0).clamp(0.0, 0.95);
    let rays = amount.round().clamp(3.0, 400.0);
    let half = (thickness / 100.0 * 0.35 + 0.02) * match style.round() as i32 {
        0 => 1.2,
        2 => 0.45,
        3 => 0.8,
        _ => 1.0,
    };
    let mix = opacity.clamp(0.0, 1.0);
    let spin = (seed - 7.0) * 0.07;
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let dx = x as f64 - ox;
            let dy = y as f64 - oy;
            let r = dx.hypot(dy);
            if r < min_r || r > max_r {
                continue;
            }
            let ang = dy.atan2(dx) + spin;
            let t = (ang + std::f64::consts::PI) / std::f64::consts::TAU * rays;
            let frac = (t.fract() - 0.5).abs();
            let wobble = 1.0 + ((t.floor() * 12.9898 + seed).sin() * 43758.5453).fract() * variation;
            let taper = if style.round() as i32 == 1 { ((r - min_r) / (max_r - min_r).max(1.0)).clamp(0.15, 1.0) } else { 1.0 };
            if frac < half * taper * wobble {
                let ink = fill_ink(fill, color, second, (r - min_r) / (max_r - min_r).max(1.0));
                mix_ink(row, src, x, y, ink, mix);
            }
        }
    });
    out
}

fn pattern(src: &Pixels, motif: f64, ink_c: f64, bg_c: f64, scale: f64, rotate: f64, ox: f64, oy: f64, opacity: f64) -> Pixels {
    let mut out = src.clone();
    let step = (scale / 8.0).max(4.0);
    let rad = rotate.to_radians();
    let (ca, sa) = (rad.cos(), rad.sin());
    let ink = unpack_rgb(ink_c);
    let bg = unpack_rgb(bg_c);
    let mix = opacity.clamp(0.0, 1.0);
    let kind = motif.round().clamp(0.0, 21.0) as i32;
    let shift_x = src.width as f64 * ox / 100.0;
    let shift_y = src.height as f64 * oy / 100.0;
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let dx = x as f64 - shift_x;
            let dy = y as f64 - shift_y;
            let u = (dx * ca + dy * sa) / step;
            let v = (-dx * sa + dy * ca) / step;
            let fu = u.fract().abs();
            let fv = v.fract().abs();
            let on = match kind {
                1 => ((u.floor() as i32 + v.floor() as i32) % 2 == 0) && (fu - 0.5).hypot(fv - 0.5) < 0.28,
                2 => fv < 0.22,
                3 => fu < 0.22,
                4 => (fu + fv).fract() < 0.28,
                5 => (u.floor() as i32 + v.floor() as i32) % 2 == 0,
                6 => fu < 0.16 || fv < 0.16 || (fu > 0.42 && fu < 0.58) || (fv > 0.42 && fv < 0.58),
                7 => (fu - 0.5).abs() + (fv - 0.5).abs() < 0.28,
                8 => (fv - (fu * 2.0).fract()).abs() < 0.16 || (fv - (1.0 - (fu * 2.0).fract())).abs() < 0.16,
                9 => (fv - 0.5 - 0.25 * (fu * std::f64::consts::TAU).sin()).abs() < 0.12,
                10 => fv < 0.18 || (fu + if v.floor() as i32 % 2 == 0 { 0.0 } else { 0.5 }).fract() < 0.12,
                11 => {
                    let hx = (fu - 0.5).abs();
                    let hy = (fv - 0.5).abs();
                    hx * 0.866 + hy * 0.5 > 0.38
                }
                12 => fv > fu && fv > 1.0 - fu,
                13 => (fu - 0.5).abs() * 0.7 + (fv - 0.5).abs() * 0.7 + ((fu - fv).abs()) * 0.2 < 0.28,
                14 => (fu - 0.5).abs() < 0.12 || (fv - 0.5).abs() < 0.12,
                15 => (fv - ((u.floor() as i32 % 2) as f64) * 0.35 - 0.2).abs() < 0.16,
                16 => (fu + fv * 0.5).fract() < 0.22,
                17 => ((x.wrapping_mul(17).wrapping_add(y.wrapping_mul(31))) % 11) < 4,
                18 => ((x.wrapping_mul(13).wrapping_add(y.wrapping_mul(7))) % 9) == 0,
                19 => fu < 0.08 || fv < 0.08,
                20 => ((x.wrapping_mul(29).wrapping_add(y.wrapping_mul(11))) % 13) < 3,
                21 => fu > 0.2 && fu < 0.8 && fv > 0.2 && fv < 0.8,
                _ => (fu - 0.5).hypot(fv - 0.5) < 0.28,
            };
            let color = if on { ink } else { bg };
            mix_ink(row, src, x, y, color, mix);
        }
    });
    out
}

fn halftoneprint(src: &Pixels, size: f64, ink: f64, shape: f64, angle: f64, gain: f64, paper: f64) -> Pixels {
    let mut out = halftone(src, size, 45.0 + angle, ink.round() as i32 != 2);
    let paper_rgb = unpack_rgb(paper);
    let grow = (gain / 100.0 * 18.0) as u8;
    let kind = shape.round().clamp(0.0, 3.0) as i32;
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let o = x as usize * 4;
            let dark = row[o] < 250 || row[o + 1] < 250 || row[o + 2] < 250;
            if !dark {
                row[o] = paper_rgb[0];
                row[o + 1] = paper_rgb[1];
                row[o + 2] = paper_rgb[2];
                continue;
            }
            if kind == 1 {
                row[o] = row[o].saturating_sub(grow / 3);
            } else if kind == 3 && (x + y) % 3 == 0 {
                row[o] = paper_rgb[0];
                row[o + 1] = paper_rgb[1];
                row[o + 2] = paper_rgb[2];
            }
            if ink.round() as i32 == 2 {
                let yv = ((row[o] as u16 + row[o + 1] as u16 + row[o + 2] as u16) / 3) as u8;
                row[o] = yv;
                row[o + 1] = yv;
                row[o + 2] = yv;
            }
        }
    });
    out
}

fn bokeh(src: &Pixels, amount: f64, size: f64, variation: f64, shape: f64, softness: f64, brightness: f64, distribution: f64, rim: f64, colors: f64, tint: f64, seed: f64) -> Pixels {
    let mut out = src.clone();
    let base = (size * 18.0).max(2.0);
    let count = (amount * 40.0) as u32 + 4;
    let kind = shape.round().clamp(0.0, 5.0) as i32;
    let dist = distribution.round().clamp(0.0, 4.0) as i32;
    let salt = seed.round().max(1.0) as u32;
    let tint_rgb = unpack_rgb(tint);
    let color_mode = colors.round().clamp(0.0, 2.0) as i32;
    for n in 0..count {
        let mut cx = (n.wrapping_mul(1103515245).wrapping_add(12345 + salt * 97) % src.width.max(1)) as i32;
        let mut cy = (n.wrapping_mul(214013).wrapping_add(2531011 + salt * 53) % src.height.max(1)) as i32;
        match dist {
            1 => {
                if n % 2 == 0 {
                    cx = (cx as u32 % (src.width / 4).max(1)) as i32;
                } else {
                    cx = src.width as i32 - 1 - (cx as u32 % (src.width / 4).max(1)) as i32;
                }
            }
            2 => {
                cx = src.width as i32 / 2 + (cx - src.width as i32 / 2) / 3;
                cy = src.height as i32 / 2 + (cy - src.height as i32 / 2) / 3;
            }
            3 => cy = src.height as i32 / 2 + cy / 2,
            4 => cy /= 2,
            _ => {}
        }
        let jitter = 1.0 + ((n % 7) as f64 / 7.0 - 0.5) * variation * 1.4;
        let r = (base * jitter).max(2.0) as i32;
        for y in (cy - r)..=(cy + r) {
            for x in (cx - r)..=(cx + r) {
                if x < 0 || y < 0 || x >= src.width as i32 || y >= src.height as i32 {
                    continue;
                }
                let dx = (x - cx) as f64 / r as f64;
                let dy = (y - cy) as f64 / r as f64;
                let d = match kind {
                    1 => dx.abs().max(dy.abs() * 1.15),
                    2 => dx.abs() + dy.abs(),
                    3 => {
                        let hx = dx.abs();
                        let hy = -dy;
                        (hx * hx + hy * hy - 1.0).powi(3) - hx * hx * hy.powi(3)
                    }
                    4 => dx.abs() * 0.7 + dy.abs() * 0.7 + (dx.abs() - dy.abs()).abs() * 0.3,
                    5 => (dx.hypot(dy) - 0.72).abs() * 2.2,
                    _ => dx * dx + dy * dy,
                };
                let inside = if kind == 3 { d <= 0.0 } else { d <= 1.0 };
                if !inside {
                    continue;
                }
                let edge = if kind == 3 { 1.0 } else { (1.0 - d).max(0.0) };
                let mut fall = edge.powf(0.4 + (1.0 - softness) * 1.6);
                if rim > 0.0 && edge < 0.35 {
                    fall += rim * (0.35 - edge) * 1.8;
                }
                let i = ((y as u32 * src.width + x as u32) * 4) as usize;
                let add = (fall * amount * brightness * 110.0) as u8;
                let paint = match color_mode {
                    1 => tint_rgb,
                    2 => fill_ink(2.0, 16777215.0, 0.0, n as f64 / count.max(1) as f64),
                    _ => [src.rgba[i].saturating_add(40), src.rgba[i + 1].saturating_add(40), src.rgba[i + 2].saturating_add(20)],
                };
                for c in 0..3 {
                    let lift = (add as f64 * paint[c] as f64 / 255.0) as u8;
                    out.rgba[i + c] = out.rgba[i + c].saturating_add(lift);
                }
            }
        }
    }
    out
}

fn flare(src: &Pixels, px: f64, py: f64, brightness: f64, size: f64, rays: f64, ray_len: f64, reflections: f64, halo: f64, color: f64, rainbow: f64, spin: f64) -> Pixels {
    let mut out = src.clone();
    let cx = px * (src.width.saturating_sub(1) as f64);
    let cy = py * (src.height.saturating_sub(1) as f64);
    let radius = src.width.max(src.height) as f64 * (0.12 + size * 0.46);
    let tint = unpack_rgb(color);
    let kind = rays.round().clamp(0.0, 3.0) as i32;
    let reach = radius * (0.4 + ray_len * 1.4);
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let dx = x as f64 - cx;
            let dy = y as f64 - cy;
            let dist = dx.hypot(dy);
            let d = (dist / radius).min(1.0);
            let mut add = (1.0 - d).powi(2) * brightness * 180.0;
            if kind > 0 && dist < reach {
                let ang = dy.atan2(dx) + spin.to_radians();
                let spoke = match kind {
                    1 => ang.sin().abs().min(ang.cos().abs()),
                    3 => (ang.sin().abs() * 0.15 + 0.02).recip().min(8.0) / 8.0,
                    _ => {
                        let a = (ang * 4.0).sin().abs();
                        1.0 - a
                    }
                };
                add += (1.0 - dist / reach) * spoke.max(0.0) * brightness * 90.0;
            }
            if halo > 0.0 {
                let ring = ((dist / (radius * 1.35) - 1.0).abs() * 8.0).min(1.0);
                add += (1.0 - ring) * halo * brightness * 70.0;
            }
            if reflections > 0.0 {
                let rx = src.width as f64 - 1.0 - cx;
                let ry = src.height as f64 - 1.0 - cy;
                let rd = ((x as f64 - rx).hypot(y as f64 - ry) / (radius * 0.45)).min(1.0);
                add += (1.0 - rd).powi(2) * reflections * brightness * 80.0;
            }
            let o = x as usize * 4;
            let chroma = if rainbow > 0.0 {
                fill_ink(2.0, 16777215.0, 0.0, (dist / radius.max(1.0) + spin / 360.0).fract())
            } else {
                tint
            };
            for c in 0..3 {
                let mixed = tint[c] as f64 * (1.0 - rainbow) + chroma[c] as f64 * rainbow;
                let lift = (add * mixed / 255.0).clamp(0.0, 255.0) as u8;
                row[o + c] = row[o + c].saturating_add(lift);
            }
        }
    });
    out
}

fn leak(src: &Pixels, style: f64, origin: f64, size: f64, amount: f64, stripes: f64, opposite: bool) -> Pixels {
    let rad = origin.to_radians();
    let px = (0.5 + rad.cos() * 0.48).clamp(0.0, 1.0);
    let py = (0.5 + rad.sin() * 0.48).clamp(0.0, 1.0);
    let mut out = flare(src, px, py, amount, size, 0.0, 0.0, 0.0, 0.35, 16774600.0, 0.0, 0.0);
    if opposite {
        let other = flare(src, 1.0 - px, 1.0 - py, amount * 0.7, size, 0.0, 0.0, 0.0, 0.25, 16774600.0, 0.0, 0.0);
        out.par_pixels(|i, px| {
            for c in 0..3 {
                px[c] = px[c].max(other.rgba[i + c]);
            }
        });
    }
    let tint = match style.round() as i32 {
        1 => [255, 140, 190],
        2 => [255, 210, 90],
        3 => [120, 140, 255],
        4 => [140, 255, 200],
        5 => [255, 180, 80],
        _ => [255, 170, 90],
    };
    let stripe = stripes.clamp(0.0, 1.0);
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let i = ((y * src.width + x) * 4) as usize;
            let o = x as usize * 4;
            let band = if stripe > 0.0 && (x + y / 3) % 17 < (2.0 + stripe * 4.0) as u32 { 1.0 + stripe * 0.45 } else { 1.0 };
            for c in 0..3 {
                let add = row[o + c].saturating_sub(src.rgba[i + c]) as f64 * band;
                row[o + c] = (src.rgba[i + c] as f64 + add * tint[c] as f64 / 255.0).clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}

fn beams(src: &Pixels, ox: f64, oy: f64, brightness: f64, direction: f64, aperture: f64, count: f64, length: f64, softness: f64, color: f64, variation: f64) -> Pixels {
    let mut out = src.clone();
    let cx = ox.clamp(0.0, 1.0) * src.width as f64;
    let cy = oy.clamp(0.0, 1.0) * src.height as f64;
    let reach = src.width.max(src.height) as f64 * (0.25 + length.clamp(0.0, 1.0) * 0.9);
    let rays = count.round().clamp(1.0, 30.0);
    let half = aperture.clamp(5.0, 180.0) * 0.5;
    let edge = 0.08 + softness.clamp(0.0, 1.0) * 0.35;
    out.par_rows(|y, row| {
        for x in 0..src.width {
            let dx = x as f64 - cx;
            let dy = y as f64 - cy;
            let dist = dx.hypot(dy);
            if dist > reach {
                continue;
            }
            let mut delta = dy.atan2(dx).to_degrees() - direction;
            while delta > 180.0 {
                delta -= 360.0;
            }
            while delta < -180.0 {
                delta += 360.0;
            }
            if delta.abs() > half {
                continue;
            }
            let t = (delta + half) / (half * 2.0) * rays;
            let frac = (t.fract() - 0.5).abs();
            let band = ((edge - frac) / edge).clamp(0.0, 1.0);
            let fade = (1.0 - dist / reach).clamp(0.0, 1.0);
            let wobble = 1.0 + ((t.floor() * 12.9898).sin() * 43758.5453).fract() * variation * 0.7;
            let add = band * fade * brightness * 90.0 * wobble;
            if add < 1.0 {
                continue;
            }
            let tint = unpack_rgb(color);
            let o = x as usize * 4;
            for c in 0..3 {
                row[o + c] = row[o + c].saturating_add((add * tint[c] as f64 / 255.0) as u8);
            }
        }
    });
    out
}

fn dust(src: &Pixels, amount: f64, size: f64, brightness: f64, color: f64, variation: f64, blur: f64, seed: f64) -> Pixels {
    let mut out = src.clone();
    let ink = unpack_rgb(color);
    let step = ((1.0 - amount) * 18.0 + 3.0).max(2.0) as u32;
    let salt = seed.round().max(1.0) as u32;
    let reach = ((size * 3.0 * (1.0 + 0.8 * variation.abs())) + blur * 2.0).max(0.0) as u32 + 1;
    out.par_rows(|py, row| {
          for y in py.saturating_sub(reach)..(py + reach + 1).min(src.height) {
            for x in 0..src.width {
                if x.wrapping_mul(13 + salt).wrapping_add(y.wrapping_mul(7 + salt)) % (step * 3) != 0 {
                    continue;
                }
                let jitter = 1.0 + (((x + y + salt) % 7) as f64 / 7.0 - 0.5) * variation * 1.6;
                let radius = ((size * 3.0 * jitter) + blur * 2.0).max(0.0) as i32;
                let dy = py as i32 - y as i32;
                if dy.abs() <= radius {
                    for dx in -radius..=radius {
                        let px = x as i32 + dx;
                        if px < 0 || px >= src.width as i32 {
                            continue;
                        }
                        if dx * dx + dy * dy > radius * radius && radius > 0 {
                            continue;
                        }
                        let fade = if radius == 0 { 1.0 } else { 1.0 - ((dx * dx + dy * dy) as f64).sqrt() / (radius as f64 + 0.5) * blur };
                        let i = px as usize * 4;
                        for c in 0..3 {
                            let add = (brightness * ink[c] as f64 * 0.35 * fade.max(0.15)) as u8;
                            row[i + c] = row[i + c].saturating_add(add);
                        }
                    }
                }
            }
        }
    });
    out
}

fn sparkles(src: &Pixels, amount: f64, size: f64, points: f64, brightness: f64, color: f64, giro: f64, placement: f64, seed: f64) -> Pixels {
    let mut out = src.clone();
    let ink = unpack_rgb(color);
    let count = amount.round().clamp(1.0, 100.0) as u32;
    let arm = (size * 10.0).max(2.0) as i32;
    let tips = match points.round() as i32 {
        1 => 6,
        2 => 8,
        _ => 4,
    };
    let salt = seed.round().max(1.0) as u32;
    let rot = giro.to_radians();
    for n in 0..count {
        let mut cx = (n.wrapping_mul(1103515245).wrapping_add(97 + salt * 31) % src.width.max(1)) as i32;
        let mut cy = (n.wrapping_mul(214013).wrapping_add(19 + salt * 17) % src.height.max(1)) as i32;
        if placement >= 0.5 {
            let mut best = -1.0;
            for k in 0..8 {
                let sx = ((n + k).wrapping_mul(1103515245).wrapping_add(salt * 13) % src.width.max(1)) as u32;
                let sy = ((n + k).wrapping_mul(214013).wrapping_add(salt * 29) % src.height.max(1)) as u32;
                let p = src.pixel(sx, sy);
                let bright = luma(p[0] as f64, p[1] as f64, p[2] as f64);
                if bright > best {
                    best = bright;
                    cx = sx as i32;
                    cy = sy as i32;
                }
            }
        }
        for t in 0..tips {
            let ang = t as f64 * std::f64::consts::TAU / tips as f64 + rot;
            for s in 0..=arm {
                let x = cx + (ang.cos() * s as f64).round() as i32;
                let y = cy + (ang.sin() * s as f64).round() as i32;
                if x < 0 || y < 0 || x >= src.width as i32 || y >= src.height as i32 {
                    continue;
                }
                let fade = 1.0 - s as f64 / (arm as f64 + 1.0);
                let i = ((y as u32 * src.width + x as u32) * 4) as usize;
                for c in 0..3 {
                    let add = (fade * brightness * ink[c] as f64 * 0.7) as u8;
                    out.rgba[i + c] = out.rgba[i + c].saturating_add(add);
                }
            }
        }
    }
    out
}

fn perspective(src: &Pixels, vertical: f64, horizontal: f64, crop: bool, solid: bool, bg: f64) -> Pixels {
    let mut out = src.clone();
    let w = src.width as f64;
    let h = src.height as f64;
    let fill = if solid {
        let c = unpack_rgb(bg);
        [c[0], c[1], c[2], 255]
    } else {
        [0, 0, 0, 0]
    };
    out.par_rows(|y, row| {
        let v = y as f64 / (h - 1.0).max(1.0);
        let squeeze = 1.0 - vertical * (v - 0.5);
        for x in 0..src.width {
            let u = x as f64 / (w - 1.0).max(1.0);
            let sx = (0.5 + (u - 0.5) / squeeze.max(0.2) + horizontal * (v - 0.5)) * (w - 1.0);
            if sx < 0.0 || sx > w - 1.0 {
                put_row(row, x, fill);
            } else {
                put_row(row, x, sample(src, sx, y as f64));
            }
        }
    });
    if crop {
        let mut min_x = src.width;
        let mut max_x = 0;
        for y in 0..out.height {
            for x in 0..out.width {
                if out.pixel(x, y)[3] > 0 {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                }
            }
        }
        if max_x > min_x {
            let nw = max_x - min_x + 1;
            let mut cropped = Pixels::blank(nw, out.height);
            for y in 0..out.height {
                for x in 0..nw {
                    put(&mut cropped, x, y, out.pixel(min_x + x, y));
                }
            }
            return cropped;
        }
    }
    out
}

pub fn caption(src: &Pixels, size: f64, text: &str) -> Pixels {
    caption_with(src, &[1.0, (size / 32.0 * 7.0).clamp(1.0, 30.0), 3.0, 0.0], text)
}

pub fn caption_with(src: &Pixels, values: &[f64], text: &str) -> Pixels {
    let v = |i: usize, d: f64| values.get(i).copied().unwrap_or(d);
    let position = v(0, 0.0).round().clamp(0.0, 3.0) as i32;
    let size = v(1, 7.0).clamp(1.0, 30.0);
    let margin = v(2, 3.0).clamp(0.0, 15.0);
    let align = v(3, 0.0).round().clamp(0.0, 2.0) as i32;
    let font = v(4, 0.0);
    let bold = v(5, 1.0) >= 0.5;
    let text_rgb = unpack_rgb(v(6, if position >= 2 { 16777215.0 } else { 0.0 }));
    let band_rgb = unpack_rgb(v(7, 16777215.0));
    let outline = v(8, 0.0) >= 0.5;
    let outline_rgb = unpack_rgb(v(9, 0.0));
    let outline_w = v(10, 8.0).clamp(2.0, 30.0);
    let body: String = text.chars().take(40).collect();
    let family = crate::caption_gdi::family_name(font);
    let mut pixel = ((src.width as f64 * size / 100.0).round() as i32).max(8);
    let measure = |px: i32| crate::caption_gdi::text_width(&body, px, family, bold).unwrap_or(body.chars().count() as i32 * px / 2).max(1);
    let room = (src.width as f64 * 0.94) as i32;
    let wide = measure(pixel);
    if wide > room {
        pixel = ((pixel as f64 * room as f64 / wide as f64) as i32).max(6);
    }
    let bar = (pixel as f64 * 1.3 + 2.0 * margin / 100.0 * src.width as f64).round().max(12.0) as u32;
    let overlay = position >= 2;
    let mut out = if overlay {
        src.clone()
    } else {
        Pixels::blank(src.width, src.height + bar)
    };
    let image_y = if position == 0 { bar } else { 0 };
    if !overlay {
        for y in 0..src.height {
            for x in 0..src.width {
                put(&mut out, x, y + image_y, src.pixel(x, y));
            }
        }
        let band_y = if position == 0 { 0 } else { src.height };
        let band = [band_rgb[0], band_rgb[1], band_rgb[2], 255];
        for y in band_y..band_y + bar {
            for x in 0..src.width {
                put(&mut out, x, y, band);
            }
        }
    }
    let text_w = measure(pixel) as u32;
    let pad = ((margin / 15.0) * src.width as f64 * 0.08).round() as u32 + 4;
    let cursor = match align {
        1 => pad,
        2 => src.width.saturating_sub(text_w + pad),
        _ => src.width.saturating_sub(text_w) / 2,
    };
    let text_y = if overlay {
        if position == 2 {
            pad
        } else {
            src.height.saturating_sub(pixel as u32 + pad)
        }
    } else if position == 0 {
        bar.saturating_sub(pixel as u32) / 2
    } else {
        src.height + bar.saturating_sub(pixel as u32) / 2
    };
    let radius = ((outline_w / 30.0) * pixel as f64 * 0.35).round().max(1.0) as i32;
    let drawn = crate::caption_gdi::draw_text(
        &mut out,
        &body,
        cursor as i32,
        text_y as i32,
        pixel,
        family,
        bold,
        text_rgb,
        outline.then_some((outline_rgb, radius)),
    );
    if !drawn {
        let scale = ((src.width as f64 * size / 100.0) / 7.0).round().max(1.0) as u32;
        let ink = [text_rgb[0], text_rgb[1], text_rgb[2], 255];
        let stroke = [outline_rgb[0], outline_rgb[1], outline_rgb[2], 255];
        let mut x = cursor;
        for ch in body.chars() {
            if outline {
                for dy in -radius..=radius {
                    for dx in -radius..=radius {
                        if dx == 0 && dy == 0 || dx * dx + dy * dy > radius * radius {
                            continue;
                        }
                        draw_glyph(&mut out, (x as i32 + dx).max(0) as u32, (text_y as i32 + dy).max(0) as u32, ch, scale, stroke);
                    }
                }
            }
            draw_glyph(&mut out, x, text_y, ch, scale, ink);
            if bold {
                draw_glyph(&mut out, x.saturating_add(scale.max(1)), text_y, ch, scale, ink);
            }
            x += 6 * scale;
        }
    }
    out
}

fn draw_glyph(img: &mut Pixels, x0: u32, y0: u32, ch: char, scale: u32, ink: [u8; 4]) {
    let bits = glyph(ch);
    for row in 0..7 {
        for col in 0..5 {
            if bits[row] & (1 << (4 - col)) != 0 {
                for dy in 0..scale {
                    for dx in 0..scale {
                        let x = x0 + col as u32 * scale + dx;
                        let y = y0 + row as u32 * scale + dy;
                        if x < img.width && y < img.height {
                            put(img, x, y, ink);
                        }
                    }
                }
            }
        }
    }
}

fn glyph(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0E],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x01, 0x01, 0x01, 0x01, 0x11, 0x11, 0x0E],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x0E],
        ' ' => [0, 0, 0, 0, 0, 0, 0],
        _ => [0x1F, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1F],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_blur_matches_the_direct_average() {
        let (w, h) = (37i32, 90i32);
        let src = Pixels::new(w as u32, h as u32, (0..w * h * 4).map(|i| (i * 7919 % 251) as u8).collect());
        for r in [1, 5, 40] {
            let out = box_blur(&src, r);
            for (x, y) in [(0, 0), (18, 45), (36, 89), (3, 64)] {
                let mut sum = 0;
                for dy in -r..=r {
                    for dx in -r..=r {
                        sum += src.pixel((x + dx).clamp(0, w - 1) as u32, (y + dy).clamp(0, h - 1) as u32)[1] as i32;
                    }
                }
                assert_eq!(out.pixel(x as u32, y as u32)[1] as i32, sum / ((2 * r + 1) * (2 * r + 1)));
            }
        }
    }

    #[test]
    fn catalogue_lists_original_effects() {
        let ids: Vec<_> = all_effects().into_iter().map(|e| e.id).collect();
        for id in [
            "blur", "motion", "zoom", "spin", "denoise", "median", "posterize", "threshold", "emboss",
            "edges", "sketch", "halftone", "pixelate", "pixelize", "crystallize", "negative", "fisheye", "swirl",
            "wave", "frosted", "vignette", "grain", "bw", "dehaze", "document", "chromatic", "cellophane",
            "halftoneprint", "lines", "rings", "speed", "gradient", "pattern", "edgeline", "bokeh",
            "flare", "leak", "beams", "dust", "sparkles", "glow", "spotlight", "stretch", "perspective",
            "caption",
        ] {
            assert!(ids.contains(&id), "missing {id}");
        }
    }

    #[test]
    fn dependent_params_hide_until_their_toggle_is_on() {
        let bw = all_effects().into_iter().find(|e| e.id == "bw").unwrap();
        let off = default_values(&bw);
        assert!(!param_shown(&bw, &off, 7));
        assert!(!param_shown(&bw, &off, 8));
        let mut on = off.clone();
        on[6] = 1.0;
        assert!(param_shown(&bw, &on, 7));
        assert!(param_shown(&bw, &on, 8));
        let caption = all_effects().into_iter().find(|e| e.id == "caption").unwrap();
        let band = default_values(&caption);
        assert!(param_shown(&caption, &band, 7));
        let mut overlay = band.clone();
        overlay[0] = 2.0;
        assert!(!param_shown(&caption, &overlay, 7));
        assert!(!param_shown(&caption, &overlay, 10));
        let gradient = all_effects().into_iter().find(|e| e.id == "gradient").unwrap();
        let preset = default_values(&gradient);
        assert!(!param_shown(&gradient, &preset, 1));
        let mut custom = preset.clone();
        custom[11] = 0.0;
        assert!(param_shown(&gradient, &custom, 1));
        assert_eq!(choice_options("gradient", "Degradado").unwrap().len(), 18);
        assert!(param_toggle(&bw.params[6]));
    }

    #[test]
    fn speed_fill_and_gradient_preset_change_the_picture() {
        let src = Pixels::new(32, 24, vec![90; 32 * 24 * 4]);
        let solid = apply_effect(&src, "speed", &[1.0, 70.0, 45.0, 30.0, 100.0, 50.0, 50.0, 16777215.0, 90.0, 60.0, 7.0, 0.0, 2646271.0, 0.0], 1.0);
        let rainbow = apply_effect(&src, "speed", &[1.0, 70.0, 45.0, 30.0, 100.0, 50.0, 50.0, 16777215.0, 90.0, 60.0, 7.0, 2.0, 2646271.0, 0.0], 1.0);
        assert_ne!(solid.rgba, rainbow.rgba);
        let sunset = apply_effect(&src, "gradient", &[0.0, 16746536.0, 2646271.0, 0.0, 0.0, 100.0, 50.0, 50.0, 100.0, 0.0, 16777215.0, 1.0, 9.0], 1.0);
        let ocean = apply_effect(&src, "gradient", &[0.0, 16746536.0, 2646271.0, 0.0, 0.0, 100.0, 50.0, 50.0, 100.0, 0.0, 16777215.0, 2.0, 9.0], 1.0);
        assert_ne!(sunset.rgba, ocean.rgba);
    }

    #[test]
    fn swirl_and_caption_change_the_picture() {
        let src = Pixels::new(16, 12, vec![180; 16 * 12 * 4]);
        let swirled = apply_effect(&src, "swirl", &[180.0, 70.0], 1.0);
        assert_eq!(swirled.width, 16);
        let titled = apply_effect(&src, "caption", &[32.0], 1.0);
        assert_eq!(titled.height, src.height);
        let named = apply_effect_text(&src, "caption", &[32.0], 1.0, "Hola");
        assert!(named.height > src.height);
        let top = apply_effect_text(&src, "caption", &[0.0, 7.0, 3.0, 0.0], 1.0, "Hola");
        assert!(top.height > src.height);
        assert_ne!(top.pixel(0, 0), src.pixel(0, 0));
        let black_band = apply_effect_text(&src, "caption", &[0.0, 7.0, 3.0, 0.0, 0.0, 1.0, 16777215.0, 0.0], 1.0, "Hola");
        assert_eq!(black_band.pixel(0, 0)[0], 0);
        let impact = apply_effect_text(&src, "caption", &[0.0, 12.0, 3.0, 0.0, 1.0, 1.0, 0.0, 16777215.0], 1.0, "Hola");
        assert_ne!(impact.rgba, black_band.rgba);
    }

    #[test]
    fn beams_direction_moves_the_rays() {
        let src = Pixels::new(32, 24, vec![40; 32 * 24 * 4]);
        let down = apply_effect(&src, "beams", &[18.0, 4.0, 80.0, 90.0, 70.0, 9.0, 80.0, 40.0], 1.0);
        let side = apply_effect(&src, "beams", &[18.0, 4.0, 80.0, 0.0, 70.0, 9.0, 80.0, 40.0], 1.0);
        assert_ne!(down.rgba, src.rgba);
        assert_ne!(down.rgba, side.rgba);
    }

    #[test]
    fn mosaic_averages_and_pixelize_keeps_blocks() {
        let mut rgba = vec![0u8; 8 * 8 * 4];
        for y in 0..8 {
            for x in 0..8 {
                let i = (y * 8 + x) * 4;
                let v = if x < 3 { 0 } else { 200 };
                rgba[i] = v;
                rgba[i + 1] = v;
                rgba[i + 2] = v;
                rgba[i + 3] = 255;
            }
        }
        let src = Pixels::new(8, 8, rgba);
        let mosaic = apply_effect(&src, "pixelate", &[100.0], 1.0);
        let blocks = apply_effect(&src, "pixelize", &[100.0], 1.0);
        assert_ne!(mosaic.pixel(2, 2), blocks.pixel(2, 2));
        assert_eq!(blocks.pixel(2, 2), blocks.pixel(3, 2));
    }

    #[test]
    fn stretch_uses_the_original_guides() {
        let src = Pixels::new(20, 10, vec![160; 20 * 10 * 4]);
        let out = apply_effect(&src, "stretch", &[35.0, 65.0, 35.0, 65.0, 180.0, 100.0, 0.0, 0.0], 1.0);
        assert!(out.width > src.width);
    }

    #[test]
    fn vignette_center_moves_the_dark_edge() {
        let src = Pixels::new(32, 24, vec![200; 32 * 24 * 4]);
        let mid = apply_effect(&src, "vignette", &[80.0, 50.0, 50.0, 0.0, 0.0, 0.0], 1.0);
        let shifted = apply_effect(&src, "vignette", &[80.0, 50.0, 50.0, 0.0, 60.0, 0.0], 1.0);
        assert_ne!(mid.pixel(4, 12), shifted.pixel(4, 12));
    }

    #[test]
    fn spotlight_center_moves_the_bright_spot() {
        let src = Pixels::new(32, 24, vec![80; 32 * 24 * 4]);
        let mid = apply_effect(&src, "spotlight", &[50.0, 42.0, 45.0, 35.0], 1.0);
        let shifted = apply_effect(&src, "spotlight", &[10.0, 10.0, 45.0, 35.0], 1.0);
        assert_ne!(mid.pixel(16, 10), shifted.pixel(16, 10));
    }

    #[test]
    fn leak_origin_moves_the_warm_spot() {
        let src = Pixels::new(32, 24, vec![40; 32 * 24 * 4]);
        let left = apply_effect(&src, "leak", &[0.0, 180.0, 55.0, 80.0], 1.0);
        let right = apply_effect(&src, "leak", &[0.0, 0.0, 55.0, 80.0], 1.0);
        assert_ne!(left.pixel(2, 12), right.pixel(2, 12));
    }

    #[test]
    fn rings_center_and_flare_color_change_the_picture() {
        let src = Pixels::new(32, 24, vec![90; 32 * 24 * 4]);
        let mid = apply_effect(&src, "rings", &[0.0, 50.0, 25.0, 30.0, 100.0, 50.0, 50.0, 16777215.0, 80.0], 1.0);
        let shifted = apply_effect(&src, "rings", &[0.0, 50.0, 25.0, 30.0, 100.0, 10.0, 10.0, 16777215.0, 80.0], 1.0);
        assert_ne!(mid.rgba, src.rgba);
        assert_ne!(mid.rgba, shifted.rgba);
        let warm = apply_effect(&src, "flare", &[72.0, 28.0, 75.0, 50.0, 2.0, 55.0, 60.0, 50.0, 16774600.0], 1.0);
        let cool = apply_effect(&src, "flare", &[72.0, 28.0, 75.0, 50.0, 2.0, 55.0, 60.0, 50.0, 2646271.0], 1.0);
        assert_ne!(warm.rgba, cool.rgba);
        let dots = apply_effect(&src, "pattern", &[0.0, 1973790.0, 16777215.0, 100.0, 0.0, 0.0, 0.0, 80.0], 1.0);
        let bricks = apply_effect(&src, "pattern", &[10.0, 1973790.0, 16777215.0, 100.0, 0.0, 0.0, 0.0, 80.0], 1.0);
        assert_ne!(dots.rgba, bricks.rgba);
        let normal = apply_effect(&src, "lines", &[50.0, 25.0, 2.0, 45.0, 80.0, 16777215.0, 0.0, 0.0, 2646271.0, 0.0], 1.0);
        let multiply = apply_effect(&src, "lines", &[50.0, 25.0, 2.0, 45.0, 80.0, 16777215.0, 0.0, 0.0, 2646271.0, 2.0], 1.0);
        assert_ne!(normal.rgba, multiply.rgba);
    }
}
