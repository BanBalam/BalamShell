//! Embedded native Emoji & Symbol Picker table (bilingual `en` + `es` keywords)
//! plus recent-item ordering (replaces Windows `TextInputHost.exe`, saving ~120 MB RAM).
use crate::search::fold;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Recent,
    Smileys,
    Gestures,
    Hearts,
    Objects,
    Symbols,
}

impl Category {
    pub const ALL: [Category; 6] = [Category::Recent, Category::Smileys, Category::Gestures, Category::Hearts, Category::Objects, Category::Symbols];

    pub fn icon(self) -> &'static str {
        match self {
            Category::Recent => "🕒",
            Category::Smileys => "😀",
            Category::Gestures => "👍",
            Category::Hearts => "❤️",
            Category::Objects => "🔥",
            Category::Symbols => "→",
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Category::Recent => "Recent",
            Category::Smileys => "Smileys",
            Category::Gestures => "Gestures",
            Category::Hearts => "Hearts",
            Category::Objects => "Objects",
            Category::Symbols => "Symbols",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Emoji {
    pub glyph: &'static str,
    pub category: Category,
    /// Space-separated English and Spanish search terms.
    pub keywords: &'static str,
}

macro_rules! e {
    ($g:expr, $c:ident, $k:expr) => {
        Emoji { glyph: $g, category: Category::$c, keywords: $k }
    };
}

pub const ALL: &[Emoji] = &[
    // Smileys
    e!("😀", Smileys, "grin smile happy feliz sonrisa cara"),
    e!("😃", Smileys, "smile joy happy alegre risa"),
    e!("😄", Smileys, "laugh smile happy reir contento"),
    e!("😁", Smileys, "grin teeth happy sonrisa dientes"),
    e!("😂", Smileys, "joy tears laugh crying lol risa llorar gracioso"),
    e!("🤣", Smileys, "rofl laugh floor lol carcajada risa"),
    e!("😊", Smileys, "blush smile warm tierno sonrojado feliz"),
    e!("😇", Smileys, "angel halo innocent santo"),
    e!("🙂", Smileys, "slightly smiling okay bien leve"),
    e!("😉", Smileys, "wink flirt guino"),
    e!("😍", Smileys, "heart eyes love enamorado amor"),
    e!("🥰", Smileys, "hearts love adore carino amor"),
    e!("😘", Smileys, "kiss blow love beso"),
    e!("😎", Smileys, "cool sunglasses bacano genial lentes"),
    e!("🤩", Smileys, "star eyes wow amazed increible estrella"),
    e!("🥳", Smileys, "party celebrate birthday fiesta celebrar"),
    e!("🤔", Smileys, "think hmm wonder pensar duda"),
    e!("🤨", Smileys, "raised eyebrow skeptic sospecha ceja"),
    e!("😐", Smileys, "neutral meh serio"),
    e!("😑", Smileys, "expressionless blank sin expresion"),
    e!("🙄", Smileys, "eye roll whatever ojos"),
    e!("😏", Smileys, "smirk sly picaro"),
    e!("😌", Smileys, "relieved calm paz alivio"),
    e!("😴", Smileys, "sleep tired zzz dormir sueno"),
    e!("🤯", Smileys, "mind blown explode cabeza explotar"),
    e!("😅", Smileys, "sweat smile nervous sudor nervioso"),
    e!("😬", Smileys, "grimace awkward pena incomodo"),
    e!("🥺", Smileys, "pleading puppy eyes por favor tierno"),
    e!("😢", Smileys, "cry sad tear triste llorar"),
    e!("😭", Smileys, "sob crying loud llorar mucho"),
    e!("😤", Smileys, "triumph huff steam enojado"),
    e!("😠", Smileys, "angry mad enojado molesto"),
    e!("😡", Smileys, "rage furious furioso rojo"),
    e!("😱", Smileys, "scream shocked miedo susto"),
    e!("🤗", Smileys, "hug embrace abrazo"),
    e!("🤫", Smileys, "shush quiet secret silencio secreto"),
    e!("🤭", Smileys, "oops giggle risa mano"),
    e!("🫡", Smileys, "salute respect saludo respeto"),
    e!("🫠", Smileys, "melting heat derretir"),
    e!("💀", Smileys, "skull dead skeleton calavera muerto"),
    e!("🤡", Smileys, "clown payaso"),
    e!("👻", Smileys, "ghost halloween fantasma"),
    e!("🤖", Smileys, "robot bot ai maquina"),
    // Gestures
    e!("👍", Gestures, "thumbs up yes ok good like pulgar bien si"),
    e!("👎", Gestures, "thumbs down no bad dislike mal"),
    e!("👏", Gestures, "clap applause bravo aplauso"),
    e!("🙌", Gestures, "hands up celebrate yay celebrar manos"),
    e!("🙏", Gestures, "pray please thanks gracias por favor"),
    e!("🤝", Gestures, "handshake deal agree trato acuerdo"),
    e!("✌️", Gestures, "peace victory paz victoria"),
    e!("🤞", Gestures, "fingers crossed luck suerte dedos"),
    e!("👌", Gestures, "ok perfect perfecto bien"),
    e!("🤙", Gestures, "call me shaka llamar bacano"),
    e!("👋", Gestures, "wave hello bye hola adios saludo"),
    e!("💪", Gestures, "muscle strong flex fuerza gym"),
    e!("🫶", Gestures, "heart hands love corazon manos"),
    e!("👀", Gestures, "eyes look see mirar ojos"),
    e!("🧠", Gestures, "brain smart mind cerebro mente"),
    e!("👉", Gestures, "point right senalar derecha"),
    e!("👈", Gestures, "point left senalar izquierda"),
    e!("👇", Gestures, "point down abajo"),
    e!("👆", Gestures, "point up arriba"),
    // Hearts
    e!("❤️", Hearts, "red heart love corazon rojo amor"),
    e!("🧡", Hearts, "orange heart corazon naranja"),
    e!("💛", Hearts, "yellow heart corazon amarillo"),
    e!("💚", Hearts, "green heart corazon verde"),
    e!("💙", Hearts, "blue heart corazon azul"),
    e!("💜", Hearts, "purple heart corazon morado"),
    e!("🖤", Hearts, "black heart corazon negro"),
    e!("🤍", Hearts, "white heart corazon blanco"),
    e!("💔", Hearts, "broken heart corazon roto"),
    e!("❤️‍🔥", Hearts, "fire heart passion fuego amor"),
    e!("💯", Hearts, "hundred 100 perfect cien"),
    e!("✨", Hearts, "sparkles magic shine brillo estrellas"),
    e!("⭐", Hearts, "star favorite estrella favorito"),
    e!("🌟", Hearts, "glowing star estrella brillante"),
    // Objects
    e!("🔥", Objects, "fire hot lit flame fuego caliente"),
    e!("⚡", Objects, "lightning bolt fast electric rayo rapido"),
    e!("🚀", Objects, "rocket launch ship cohete lanzar"),
    e!("🎉", Objects, "party popper confetti fiesta celebrar"),
    e!("🎯", Objects, "target bullseye goal meta objetivo"),
    e!("💡", Objects, "idea bulb light bombilla idea"),
    e!("📌", Objects, "pin pushpin fijar chincheta"),
    e!("📎", Objects, "paperclip attach clip adjuntar"),
    e!("📝", Objects, "memo note write nota escribir"),
    e!("📁", Objects, "folder directory carpeta archivo"),
    e!("📄", Objects, "page document file documento"),
    e!("🔒", Objects, "lock secure private candado seguro"),
    e!("🔓", Objects, "unlock open abierto candado"),
    e!("🔑", Objects, "key password llave clave"),
    e!("🛠️", Objects, "tools wrench build fix herramientas reparar"),
    e!("⚙️", Objects, "gear settings config configuracion"),
    e!("💻", Objects, "laptop computer code pc computadora"),
    e!("🖥️", Objects, "desktop monitor screen pantalla escritorio"),
    e!("📱", Objects, "phone mobile celular telefono"),
    e!("🎧", Objects, "headphones music audio audifonos musica"),
    e!("🎤", Objects, "microphone mic call microfono llamada"),
    e!("📷", Objects, "camera photo camara foto"),
    e!("🎮", Objects, "game controller play juego mando"),
    e!("🎵", Objects, "music note song musica cancion"),
    e!("☕", Objects, "coffee cafe taza"),
    e!("🍕", Objects, "pizza food comida"),
    e!("🏆", Objects, "trophy win award trofeo ganar"),
    e!("🐛", Objects, "bug insect error bicho"),
    e!("📦", Objects, "package box release paquete caja"),
    e!("🗓️", Objects, "calendar date schedule calendario fecha"),
    e!("⏰", Objects, "alarm clock time reloj hora"),
    e!("🌍", Objects, "earth world globe mundo tierra"),
    e!("☀️", Objects, "sun sunny bright sol"),
    e!("🌙", Objects, "moon night luna noche"),
    e!("🌧️", Objects, "rain cloud lluvia"),
    // Symbols & Arrows & Math
    e!("✅", Symbols, "check done yes ok listo correcto verde"),
    e!("❌", Symbols, "cross no cancel error equis mal"),
    e!("⚠️", Symbols, "warning alert caution aviso alerta"),
    e!("ℹ️", Symbols, "info information informacion"),
    e!("❓", Symbols, "question help pregunta"),
    e!("❗", Symbols, "exclamation alert importante"),
    e!("➕", Symbols, "plus add mas sumar"),
    e!("➖", Symbols, "minus subtract menos restar"),
    e!("→", Symbols, "arrow right flecha derecha"),
    e!("←", Symbols, "arrow left flecha izquierda"),
    e!("↑", Symbols, "arrow up flecha arriba"),
    e!("↓", Symbols, "arrow down flecha abajo"),
    e!("↔", Symbols, "arrow both horizontal flecha doble"),
    e!("⇒", Symbols, "implies double arrow implica"),
    e!("•", Symbols, "bullet dot punto vineta"),
    e!("·", Symbols, "middle dot interpunct punto medio"),
    e!("—", Symbols, "em dash raya guion largo"),
    e!("–", Symbols, "en dash guion medio"),
    e!("…", Symbols, "ellipsis dots puntos suspensivos"),
    e!("©", Symbols, "copyright derechos autor"),
    e!("™", Symbols, "trademark marca registrada"),
    e!("®", Symbols, "registered marca"),
    e!("°", Symbols, "degree temperature grado temperatura"),
    e!("±", Symbols, "plus minus mas menos"),
    e!("×", Symbols, "multiply times multiplicar por"),
    e!("÷", Symbols, "divide dividir"),
    e!("≠", Symbols, "not equal distinto"),
    e!("≈", Symbols, "approx approximately aproximado"),
    e!("≤", Symbols, "less equal menor igual"),
    e!("≥", Symbols, "greater equal mayor igual"),
    e!("∞", Symbols, "infinity infinito"),
    e!("€", Symbols, "euro currency moneda"),
    e!("£", Symbols, "pound currency libra"),
    e!("¥", Symbols, "yen currency"),
    e!("«", Symbols, "guillemet quote comillas"),
    e!("»", Symbols, "guillemet quote comillas"),
];

pub const MAX_RECENTS: usize = 24;

/// Records a picked emoji/symbol at the front of `recents`, deduplicating and capping length.
pub fn record_recent(recents: &mut Vec<String>, glyph: &str) {
    if glyph.is_empty() {
        return;
    }
    recents.retain(|g| g != glyph);
    recents.insert(0, glyph.to_string());
    recents.truncate(MAX_RECENTS);
}

fn fold_text(s: &str) -> String {
    s.chars().flat_map(|c| fold(c).to_lowercase()).collect()
}

/// Returns emojis matching `query` (bilingual `en` + `es` multi-word search), or filtered by `category`.
pub fn query(q: &str, category: Category, recents: &[String]) -> Vec<String> {
    let words: Vec<String> = q.split_whitespace().map(fold_text).filter(|w| !w.is_empty()).collect();
    if !words.is_empty() {
        return ALL
            .iter()
            .filter(|item| {
                let hay = fold_text(item.keywords);
                words.iter().all(|w| hay.contains(w.as_str()) || item.glyph == w)
            })
            .map(|item| item.glyph.to_string())
            .collect();
    }
    if category == Category::Recent {
        if !recents.is_empty() {
            return recents.to_vec();
        }
        return ALL.iter().take(24).map(|e| e.glyph.to_string()).collect();
    }
    ALL.iter().filter(|e| e.category == category).map(|e| e.glyph.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bilingual_search_finds_english_and_spanish_keywords() {
        assert!(query("fire", Category::Smileys, &[]).iter().any(|g| g == "🔥"));
        assert!(query("fuego", Category::Smileys, &[]).iter().any(|g| g == "🔥"));
        assert!(query("flecha derecha", Category::Smileys, &[]).iter().any(|g| g == "→"));
        assert!(query("corazon rojo", Category::Smileys, &[]).iter().any(|g| g == "❤️"));
        assert!(query("risa", Category::Smileys, &[]).iter().any(|g| g == "😂"));
    }

    #[test]
    fn recents_deduplicate_order_most_recent_first_and_cap() {
        let mut recents = Vec::new();
        record_recent(&mut recents, "🔥");
        record_recent(&mut recents, "🚀");
        record_recent(&mut recents, "🔥");
        assert_eq!(recents, vec!["🔥", "🚀"]);
        assert_eq!(query("", Category::Recent, &recents), vec!["🔥", "🚀"]);

        for i in 0..35 {
            record_recent(&mut recents, &format!("e{i}"));
        }
        assert_eq!(recents.len(), MAX_RECENTS);
        assert_eq!(recents[0], "e34");
    }
}
