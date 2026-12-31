//! Which of the translator's languages a text is in, told from the text alone
//! and on this computer. The answer is a language or nothing: a wrong guess
//! costs a wrong model's download, so an unsure one is left to the person.
//!
//! The scores come from fastText's language identification model, read here
//! without its library. Letters a language does not have then rule it out,
//! which tells apart the neighbours the model mixes up in short phrases.
use std::{collections::HashMap, sync::LazyLock};

/// `lid.176.ftz` as published; see NOTICE.txt.
const MODEL: &[u8] = include_bytes!("language.ftz");
static LANGUAGES: LazyLock<Model> =
    LazyLock::new(|| Model::read(Reader(MODEL)).expect("built-in language model"));

/// Letters looked at, at most, and in one piece of a longer text.
const MAX_CHARS: usize = 6000;
const PIECE_CHARS: usize = 240;
/// A shorter text has to be surer of itself.
const SHORT_LETTERS: f32 = 60.0;
const SURE_SHORT: f32 = 0.9;
const SURE: f32 = 0.7;
/// What a hint needs from the text to be believed.
const PLAUSIBLE: f32 = 0.15;

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }
    fn flag(&mut self) -> Option<bool> {
        Some(self.take(1)? == [1])
    }
    fn int(&mut self) -> Option<usize> {
        usize::try_from(i32::from_le_bytes(self.take(4)?.try_into().ok()?)).ok()
    }
    fn long(&mut self) -> Option<usize> {
        usize::try_from(i64::from_le_bytes(self.take(8)?.try_into().ok()?)).ok()
    }
    fn floats(&mut self, count: usize) -> Option<Vec<f32>> {
        let bytes = self.take(count.checked_mul(4)?)?.chunks_exact(4);
        Some(
            bytes
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .collect(),
        )
    }
    fn word(&mut self) -> Option<&'a str> {
        let end = self.0.iter().position(|byte| *byte == 0)?;
        let word = std::str::from_utf8(self.take(end)?).ok()?;
        self.take(1)?;
        Some(word)
    }
}

/// A product quantizer: vectors kept as one byte for every few values.
struct Quantizer {
    parts: usize,
    width: usize,
    last: usize,
    centroids: Vec<f32>,
}

impl Quantizer {
    fn read(file: &mut Reader) -> Option<Self> {
        let size = file.int()?;
        Some(Self {
            parts: file.int()?,
            width: file.int()?,
            last: file.int()?,
            centroids: file.floats(size * 256)?,
        })
    }
}

struct Model {
    words: HashMap<&'static str, usize>,
    /// Hashed pieces of words that kept a vector.
    pieces: HashMap<usize, usize>,
    buckets: usize,
    width: usize,
    codes: &'static [u8],
    vectors: Quantizer,
    norms: Option<(&'static [u8], Quantizer)>,
    labels: Vec<&'static str>,
    /// The output tree's nodes, and each label's way down from its leaf.
    nodes: Vec<f32>,
    paths: Vec<Vec<(usize, bool)>>,
}

impl Model {
    fn read(mut file: Reader<'static>) -> Option<Self> {
        if (file.int()?, file.int()?) != (793_712_314, 12) {
            return None;
        }
        let width = file.int()?;
        // Training settings; the last read is the longest piece of a word.
        file.take(7 * 4)?;
        let buckets = file.int()?;
        if (file.int()?, file.int()?) != (2, 4) {
            return None;
        }
        file.take(4 + 8)?;
        let (entries, known, count) = (file.int()?, file.int()?, file.int()?);
        file.long()?;
        let kept = file.long()?;
        let mut words = HashMap::new();
        let (mut labels, mut seen) = (Vec::new(), Vec::new());
        for index in 0..entries {
            let word = file.word()?;
            let times = file.long()?;
            file.take(1)?;
            if index < known {
                words.insert(word, index);
            } else {
                labels.push(word.strip_prefix("__label__")?);
                seen.push(times);
            }
        }
        let pieces = (0..kept)
            .map(|_| Some((file.int()?, known + file.int()?)))
            .collect::<Option<_>>()?;
        if !file.flag()? {
            return None;
        }
        let normed = file.flag()?;
        let rows = file.long()?;
        file.long()?;
        let size = file.int()?;
        let codes = file.take(size)?;
        let vectors = Quantizer::read(&mut file)?;
        let norms = if normed {
            Some((file.take(rows)?, Quantizer::read(&mut file)?))
        } else {
            None
        };
        if file.flag()? || (file.long()?, file.long()?) != (count, width) {
            return None;
        }
        let nodes = file.floats(count * width)?;
        (labels.len() == count && file.0.is_empty()).then(|| Self {
            words,
            pieces,
            buckets,
            width,
            codes,
            vectors,
            norms,
            labels,
            nodes,
            paths: paths(seen),
        })
    }

    fn add(&self, sum: &mut [f32], row: usize) {
        let norm = self.norms.as_ref().map_or(1.0, |(codes, quantizer)| {
            quantizer.centroids[usize::from(codes[row])]
        });
        let q = &self.vectors;
        for (part, code) in self.codes[row * q.parts..][..q.parts].iter().enumerate() {
            let width = if part + 1 == q.parts { q.last } else { q.width };
            let start = part * 256 * q.width + usize::from(*code) * width;
            let values = &q.centroids[start..start + width];
            for (value, add) in sum[part * q.width..].iter_mut().zip(values) {
                *value += norm * add;
            }
        }
    }

    /// The probability of every label.
    fn scores(&self, text: &str) -> Vec<f32> {
        let mut rows: Vec<usize> = Vec::new();
        for word in text.split_whitespace() {
            rows.extend(self.words.get(word));
            let word = format!("<{word}>");
            let starts: Vec<usize> = word
                .char_indices()
                .map(|(at, _)| at)
                .chain([word.len()])
                .collect();
            for (first, start) in starts.iter().enumerate() {
                for end in starts.iter().skip(first + 2).take(3) {
                    // FNV-1a over signed bytes, as the model was trained.
                    let hash = word.as_bytes()[*start..*end].iter().fold(
                        2_166_136_261_u32,
                        |hash, byte| {
                            (hash ^ i32::from(*byte as i8) as u32).wrapping_mul(16_777_619)
                        },
                    );
                    rows.extend(self.pieces.get(&(hash as usize % self.buckets)));
                }
            }
        }
        rows.extend(self.words.get("</s>"));
        let mut sum = vec![0.0; self.width];
        for row in &rows {
            self.add(&mut sum, *row);
        }
        let count = rows.len().max(1) as f32;
        let nodes: Vec<f32> = self
            .nodes
            .chunks_exact(self.width)
            .map(|node| {
                let dot: f32 = node.iter().zip(&sum).map(|(a, b)| a * b / count).sum();
                1.0 / (1.0 + (-dot).exp())
            })
            .collect();
        self.paths
            .iter()
            .map(|path| {
                path.iter()
                    .map(|(node, right)| {
                        if *right {
                            nodes[*node]
                        } else {
                            1.0 - nodes[*node]
                        }
                    })
                    .product()
            })
            .collect()
    }
}

/// The Huffman tree fastText builds over its labels, most frequent first.
fn paths(mut seen: Vec<usize>) -> Vec<Vec<(usize, bool)>> {
    let leaves = seen.len();
    let mut up = vec![None; 2 * leaves];
    let (mut leaf, mut node) = (leaves, leaves);
    for parent in leaves..(2 * leaves).saturating_sub(1) {
        let mut total = 0;
        for right in [false, true] {
            let inner = seen.get(node).copied().unwrap_or(usize::MAX);
            let next = if leaf > 0 && seen[leaf - 1] < inner {
                leaf -= 1;
                leaf
            } else {
                node += 1;
                node - 1
            };
            total += seen[next];
            up[next] = Some((parent - leaves, right));
        }
        seen.push(total);
    }
    (0..leaves)
        .map(|leaf| std::iter::successors(up[leaf], |(parent, _)| up[parent + leaves]).collect())
        .collect()
}

/// Every letter beyond a to z that the language writes, for those the model
/// takes for one another. A letter outside the list speaks against it.
const LETTERS: &[(&str, &str)] = &[
    ("af", "áéíóúýèêëîïôöûüŉ"),
    ("az", "çəğıi̇öşü"),
    ("bs", "čćđšž"),
    ("ca", "àçèéíïòóúü·"),
    ("cs", "áčďéěíňóřšťúůýž"),
    ("da", "æøåé"),
    ("de", "äöüß"),
    ("es", "áéíñóúü"),
    ("et", "äõöüšž"),
    ("eu", "ñç"),
    ("fi", "äöåšž"),
    ("fr", "àâæçèéêëîïôœùûüÿ"),
    ("gl", "áéíïñóúü"),
    ("hr", "čćđšž"),
    ("hu", "áéíóöőúüű"),
    ("id", "é"),
    ("is", "áðéíóúýþæö"),
    ("it", "àèéìíîòóùú"),
    ("lt", "ąčęėįšųūž"),
    ("lv", "āčēģīķļņšūž"),
    ("ms", "é"),
    ("mt", "àċèġħìîòùż"),
    ("nl", "áéíóúèëïöüĳ"),
    ("nn", "æøåéèêóòô"),
    ("no", "æøåéèêóòô"),
    ("pl", "ąćęłńóśźż"),
    ("pt", "áâãàçéêíóôõúü"),
    ("ro", "ăâîșțşţ"),
    ("sh", "čćđšž"),
    ("sk", "áäčďéíĺľňóôŕšťúýž"),
    ("sl", "čšž"),
    ("sq", "çë"),
    ("sv", "åäöéà"),
    ("tl", "áéíñóú"),
    ("tr", "çğıi̇öşüâîû"),
    (
        "vi",
        "àáâãèéêìíòóôõùúýăđĩũơưạảấầẩẫậắằẳẵặẹẻẽếềểễệỉịọỏốồổỗộớờởỡợụủứừửữựỳỵỷỹ",
    ),
    ("be", "абвгдеёжзійклмнопрстуўфхцчшыьэюя"),
    ("bg", "абвгдежзийклмнопрстуфхцчшщъьюя"),
    ("mk", "абвгдѓежзѕијклљмнњопрстќуфхцчџш"),
    ("ru", "абвгдеёжзийклмнопрстуфхцчшщъыьэюя"),
    ("sr", "абвгдђежзијклљмнњопрстћуфхцчџшčćđšž"),
    ("uk", "абвгґдеєжзиіїйклмнопрстуфхцчшщьюя"),
];

/// Common words that tell a language from the neighbours the model takes for it.
const WORDS: &[(&str, &str)] = &[
    (
        "cs",
        "se jsem jsou jsme není také nebo který která které když jako pro co roce být bylo ještě ve více byl byla dnes její už podle kolik",
    ),
    (
        "sk",
        "sa som sú sme nie tiež alebo ktorý ktorá ktoré keď ako pre čo roku byť bolo ešte vo viac budú bol bola dnes jej už podľa všetko všetkým koľko",
    ),
    (
        "uk",
        "і та що як це цей його від або також буде були якщо де є й ми ви скільки вам за",
    ),
    (
        "ru",
        "и что как это этот его от или также будет были если где есть мы вы сколько вам за",
    ),
    (
        "be",
        "і ў што як гэта ад або таксама дзе ёсць вам за колькі",
    ),
    (
        "bg",
        "е са че които ще от това къде или ви и за колко",
    ),
    (
        "sr",
        "је су што који ће од где gde uvek posle vreme deca reč колико вам и",
    ),
    (
        "hr",
        "tko tijekom što tisuća obitelj točno sveučilište kolodvor vlak siječnja kruh općina nogomet",
    ),
    (
        "bs",
        "ko tokom šta hiljada porodica tačno univerzitet stanica voz januara hljeb općina fudbal biblioteka",
    ),
    (
        "sl",
        "in so ki kje tudi lahko zelo bodo bo vsem bila bilo pri kaj sem",
    ),
    (
        "da",
        "af efter nogle hvad kun meget ud op blev bliver været mig sig nu vil i hjælpen",
    ),
    (
        "no",
        "av etter noen hva bare mye ut opp ble blir vært meg seg nå vil i har hjelpen",
    ),
    (
        "nn",
        "ikkje eg ein eit dei frå kva kvar kor korleis noko berre vere vart mykje nokre vil i har",
    ),
    (
        "sv",
        "och inte är jag av från ett efter vad skulle för att ska i har",
    ),
    (
        "id",
        "karena bisa kamu kemarin kantor uang mobil kalau pemerintah stasiun depan besok baru",
    ),
    (
        "ms",
        "kerana awak baharu kerajaan semalam hadapan ialah wang pejabat mahu manakah sahaja selepas esok",
    ),
    (
        "es",
        "el los las y del ayer hoy muy más también son fue pero con dónde",
    ),
    (
        "gl",
        "unha non onte hoxe moi máis tamén dúas bos boas os as cunha polo o mañá",
    ),
    (
        "pt",
        "uma não ontem hoje muito mais também são você em os as pelo o amanhã",
    ),
    (
        "ca",
        "amb els les és però molt avui ahir també són més va voldria i",
    ),
    (
        "af",
        "nie vir jy ek hulle nuwe gister skole hy sal die",
    ),
    (
        "nl",
        "de een niet voor zijn ik nieuwe gisteren zij wij je",
    ),
];

/// Characters only one of the two ways of writing Chinese uses.
const SIMPLIFIED: &str = "这们来时说国会对学车东长开关问间门马鸟鱼语请让认为与书买卖头实点电话见现观难欢边过还进远运动务员图团园场报张经给绝统红约级网线织结总样条机权极检术业丛严丧个临举义乐习乡产亲亿仅从仓价众优传伤体两写军农决况净准几击划则刚创别办劳势区医单卫压厅历县参双发变叶号听启围处备复够夹奖妇妈孙宁宝审宽寻导层属岁币师帮应庆库废弃归录彻态怀怜战户护择拥据损换摆断旧显晓权构标树桥欧毕汉汤沟泽济测浓润满灭灵灾炼热爱牵状独狱献环产疗盖盘矿码离种积称稳穷窃竞笔签简粮紧纪纯纲纸练终细绍维绿续罗罚义职联肃肠脑艺节范荐药营蓝虑虽补装观规视览觉触计订议记讲许论设访证评识诉译试该详误谁调谈谢贝负财责败货质贵费资赏赛赵跃轮软轻载较输辑达迁选递邮郑释钟钢钱铁银锁错阳阴际陆险随隐难静页顶项顺须顾预领频题额颜风飞饭馆驶驻骂验鲜麦黄齐";
const TRADITIONAL: &str = "這們來時說國會對學車東長開關問間門馬鳥魚語請讓認為與書買賣頭實點電話見現觀難歡邊過還進遠運動務員圖團園場報張經給絕統紅約級網線織結總樣條機權極檢術業叢嚴喪個臨舉義樂習鄉產親億僅從倉價眾優傳傷體兩寫軍農決況淨準幾擊劃則剛創別辦勞勢區醫單衛壓廳歷縣參雙發變葉號聽啟圍處備複夠夾獎婦媽孫寧寶審寬尋導層屬歲幣師幫應慶庫廢棄歸錄徹態懷憐戰戶護擇擁據損換擺斷舊顯曉構標樹橋歐畢漢湯溝澤濟測濃潤滿滅靈災煉熱愛牽狀獨獄獻環療蓋盤礦碼離種積稱穩窮竊競筆簽簡糧緊紀純綱紙練終細紹維綠續羅罰職聯肅腸腦藝節範薦藥營藍慮雖補裝規視覽覺觸計訂議記講許論設訪證評識訴譯試該詳誤誰調談謝貝負財責敗貨質貴費資賞賽趙躍輪軟輕載較輸輯達遷選遞郵鄭釋鐘鋼錢鐵銀鎖錯陽陰際陸險隨隱靜頁頂項順須顧預領頻題額顏風飛飯館駛駐罵驗鮮麥黃齊";

fn chinese(text: &str) -> Option<&'static str> {
    let count = |set: &str| text.chars().filter(|c| set.contains(*c)).count();
    let (simplified, traditional) = (count(SIMPLIFIED), count(TRADITIONAL));
    match simplified.cmp(&traditional) {
        std::cmp::Ordering::Greater => Some("zh-Hans"),
        std::cmp::Ordering::Less => Some("zh-Hant"),
        std::cmp::Ordering::Equal => None,
    }
}

/// The translator's name for one of the model's languages.
fn known(label: &'static str) -> &'static str {
    match label {
        "no" => "nb",
        "wuu" | "yue" => "zh",
        "arz" => "ar",
        other => other,
    }
}

type Scores = HashMap<&'static str, f32>;

fn piece(text: &str) -> Scores {
    let model = &*LANGUAGES;
    let kana = text.chars().any(|c| matches!(c, '\u{3041}'..='\u{30ff}'));
    let mut scores = model.scores(text);
    for (label, score) in model.labels.iter().zip(&mut scores) {
        if let Some((_, letters)) = LETTERS.iter().find(|(code, _)| code == label) {
            let foreign = text
                .chars()
                .filter(|c| c.is_alphabetic() && !c.is_ascii() && !letters.contains(*c));
            *score *= 0.2_f32.powi(foreign.take(4).count() as i32);
        }
        if let Some((_, own)) = WORDS.iter().find(|(code, _)| code == label) {
            let said = text
                .split(|c: char| !c.is_alphabetic())
                .filter(|word| own.split(' ').any(|known| known == *word));
            *score *= 2.0_f32.powi(said.take(6).count() as i32);
        }
        if (*label == "ja") != kana && matches!(known(label), "ja" | "zh") {
            *score = 0.0;
        }
    }
    let total: f32 = scores.iter().sum::<f32>().max(f32::MIN_POSITIVE);
    let mut known_scores = Scores::new();
    for (label, score) in model.labels.iter().zip(scores) {
        *known_scores.entry(known(label)).or_default() += score / total;
    }
    // The model's own Serbo-Croatian is any of its three.
    let shared = known_scores.remove("sh").unwrap_or_default();
    let three = ["bs", "hr", "sr"];
    let own: f32 = three.iter().filter_map(|code| known_scores.get(code)).sum();
    for code in three {
        if let Some(score) = known_scores.get_mut(code).filter(|_| own > 0.0) {
            *score += shared * *score / own;
        }
    }
    known_scores
}

/// Lower-case words worth reading: no addresses, numbers or signs.
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split_whitespace()
        .filter(|word| {
            word.chars().any(char::is_alphabetic)
                && !word.contains("://")
                && !word.contains(['@', '_', '\\', '#'])
                && !word.chars().any(|c| c.is_ascii_digit())
        })
        .map(str::to_lowercase)
}

/// The language of `texts`, one of `sources`, or `None` when they do not tell.
/// `hint` is what the site declares or the page around them is in; it decides
/// only between languages the text itself leaves open.
pub(super) fn detect(texts: &[String], hint: &str, sources: &[&str]) -> Option<String> {
    let mut pieces = vec![String::new()];
    let mut left = MAX_CHARS;
    for text in texts {
        // Texts of a page may differ in language; only short ones are joined.
        if pieces.last()?.chars().count() >= PIECE_CHARS / 2 {
            pieces.push(String::new());
        }
        for word in words(text) {
            let size = word.chars().count();
            if size > left {
                break;
            }
            left -= size;
            let last = pieces.last_mut()?;
            if last.chars().count() + size > PIECE_CHARS && !last.is_empty() {
                pieces.push(word);
            } else {
                last.push(' ');
                last.push_str(&word);
            }
        }
    }
    let mut scores = Scores::new();
    let mut letters = 0.0;
    for text in pieces.iter().filter(|text| !text.is_empty()) {
        let size = text.chars().filter(|c| c.is_alphabetic()).count() as f32;
        letters += size;
        for (code, score) in piece(text) {
            *scores.entry(code).or_default() += score * size;
        }
    }
    let share = |code: &str| {
        let code = if code.starts_with("zh") { "zh" } else { code };
        scores.get(code).copied().unwrap_or_default() / letters
    };
    let (best, _) = scores.iter().max_by(|a, b| a.1.total_cmp(b.1))?;
    let sure = share(best)
        >= if letters < SHORT_LETTERS {
            SURE_SHORT
        } else {
            SURE
        };
    let found = if sure {
        *best
    } else if share(hint) >= PLAUSIBLE {
        hint
    } else {
        return None;
    };
    let found = if found.starts_with("zh") {
        chinese(&pieces.concat()).or(hint.starts_with("zh").then_some(hint))?
    } else {
        found
    };
    sources.contains(&found).then(|| found.to_owned())
}

/// The translator's name for a language a site declares.
pub(super) fn declared(tag: &str) -> &str {
    let tag = tag.trim();
    let mut parts = tag.split(['-', '_']);
    let first = parts.next().unwrap_or_default();
    let is = |code: &str| first.eq_ignore_ascii_case(code);
    if is("zh") {
        let traditional = parts.any(|part| {
            ["hant", "tw", "hk", "mo"]
                .iter()
                .any(|code| part.eq_ignore_ascii_case(code))
        });
        return if traditional { "zh-Hant" } else { "zh-Hans" };
    }
    [("no", "nb"), ("iw", "he"), ("in", "id"), ("fil", "tl")]
        .iter()
        .find(|(old, _)| is(old))
        .map_or(first, |(_, code)| code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::translation::sources;

    /// One line for each of the translator's languages: its code, then
    /// phrases from two words to a long sentence.
    const PHRASES: &str = include_str!("language_phrases.txt");

    fn told(text: &str, hint: &str) -> Option<String> {
        detect(&[text.to_owned()], hint, &sources())
    }

    #[test]
    fn every_language_is_told_and_no_phrase_is_guessed_wrong() {
        let mut lines: HashMap<&str, Vec<String>> = HashMap::new();
        for line in PHRASES.lines() {
            let (code, phrases) = line.split_once('|').unwrap();
            lines
                .entry(code)
                .or_default()
                .extend(phrases.split('|').map(str::to_owned));
        }
        let mut told_alone = 0;
        for source in sources() {
            let phrases = &lines[source];
            for phrase in phrases {
                if let Some(found) = told(phrase, "") {
                    assert_eq!(found, source, "{phrase}");
                    told_alone += 1;
                }
                if let Some(found) = told(phrase, source) {
                    assert_eq!(found, source, "{phrase}");
                }
            }
            // Written nearly alike, these need the site's word.
            let hint = if matches!(source, "hr" | "bs" | "nn") {
                source
            } else {
                ""
            };
            assert_eq!(detect(phrases, hint, &sources()).as_deref(), Some(source));
        }
        let phrases: usize = lines.values().map(Vec::len).sum();
        assert!(told_alone * 5 >= phrases * 3, "{told_alone} of {phrases}");
    }

    #[test]
    fn close_neighbours_are_told_apart() {
        for (text, code) in [
            (
                "Уряд учора оголосив, що нові школи збудують наступного року.",
                "uk",
            ),
            (
                "Правительство вчера объявило, что новые школы построят в следующем году.",
                "ru",
            ),
            (
                "Vláda oznámila, že sa nové školy budú stavať budúci rok a že už sú pripravené.",
                "sk",
            ),
            (
                "Vláda oznámila, že se nové školy budou stavět příští rok a že už jsou připravené.",
                "cs",
            ),
        ] {
            for hint in ["", "ru", "uk", "cs", "sk", "en"] {
                assert_eq!(told(text, hint).as_deref(), Some(code), "{text} {hint}");
            }
        }
    }

    #[test]
    fn a_text_that_does_not_tell_stays_open() {
        for text in [
            "",
            "  \n",
            "12:30 — 45 %",
            "https://example.org/der/die/das",
            "OK",
            "Berlin",
        ] {
            assert_eq!(told(text, ""), None, "{text}");
        }
        // A language the translator does not have is not taken for a close one.
        assert_eq!(
            told(
                "Владата вчера објави дека новите училишта ќе се градат.",
                ""
            ),
            None
        );
        assert_eq!(told("საქართველოს მთავრობამ გუშინ გამოაცხადა", "ru"), None);
        assert_eq!(told("Hvala vam na pomoći", "de"), None);
        assert_eq!(told("Hvala vam na pomoći", "hr").as_deref(), Some("hr"));
        assert_eq!(told("我想喝一杯咖啡", ""), None);
        assert_eq!(
            told("我想喝一杯咖啡", "zh-Hant").as_deref(),
            Some("zh-Hant")
        );
    }

    #[test]
    fn the_longer_text_of_a_page_in_two_languages_decides() {
        let german = "Der Gletscher zieht sich jedes Jahr weiter zurück, und die Bewohner des Tals sehen die Folgen inzwischen mit bloßem Auge.";
        let english = "The glacier is retreating further every year, and the people of the valley can now see the consequences with the naked eye.";
        let page = |german_times, english_times| {
            let mut texts = vec![german.to_owned(); german_times];
            texts.extend(vec![english.to_owned(); english_times]);
            detect(&texts, "", &sources())
        };
        assert_eq!(page(5, 1).as_deref(), Some("de"));
        assert_eq!(page(1, 5).as_deref(), Some("en"));
        assert_eq!(page(3, 3), None);
    }

    #[test]
    fn a_huge_text_is_read_in_part() {
        let text = "Это очень длинная страница о погоде в горах. ".repeat(100_000);
        assert_eq!(told(&text, "").as_deref(), Some("ru"));
        assert_eq!(told(&"щ".repeat(1_000_000), ""), None);
    }

    #[test]
    fn declared_tags_are_the_translators_names() {
        for (tag, code) in [
            ("de-AT", "de"),
            ("no", "nb"),
            ("zh-TW", "zh-Hant"),
            ("zh_Hant_HK", "zh-Hant"),
            ("zh-CN", "zh-Hans"),
            ("fil-PH", "tl"),
            ("", ""),
        ] {
            assert_eq!(declared(tag), code);
        }
    }

    #[test]
    fn a_damaged_model_is_refused() {
        assert!(Model::read(Reader(&MODEL[..MODEL.len() - 1])).is_none());
        assert!(Model::read(Reader(&MODEL[4..])).is_none());
        assert!(Model::read(Reader(&[])).is_none());
    }
}
