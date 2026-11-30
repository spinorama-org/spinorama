//! Shell strings in the miniapp languages (toolkit `Language`).
//!
//! Navigation, Browse, and Settings chrome go through [`Text`] so
//! the miniapp language menu (and the Settings language picker)
//! switch them live. Deeper screens still use English literals and
//! migrate to this table incrementally; untranslated languages fall
//! back to English by construction of the match arms below.

// Rust guideline compliant 2026-02-21

use gpui_ui_kit::i18n::Language;

/// One shell string in every supported language.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Text {
    Browse,
    Compare,
    Speakers,
    SimilarSpeakers,
    SpeakerRanking,
    SpeakerEq,
    Analysis,
    Statistics,
    ParetoValueChart,
    Headphones,
    HeadphoneCatalog,
    HeadphoneRanking,
    HeadphoneEq,
    Settings,
    HelpAndLinks,
    Explore,
    SearchSpeakers,
    SearchByBrandOrModel,
    FiltersAndSort,
    Appearance,
    Theme,
    Language,
    AutoFromAppearance,
}

impl Text {
    /// The string in `language`.
    pub(crate) fn get(self, language: Language) -> &'static str {
        match language {
            Language::English => self.english(),
            Language::French => self.french(),
            Language::German => self.german(),
            Language::Spanish => self.spanish(),
            Language::Japanese => self.japanese(),
        }
    }

    const fn english(self) -> &'static str {
        match self {
            Self::Browse => "Catalogue",
            Self::Compare => "Compare",
            Self::Speakers => "Speakers",
            Self::SimilarSpeakers => "Similar speakers",
            Self::SpeakerRanking => "Speaker ranking",
            Self::SpeakerEq => "Speaker EQ",
            Self::Analysis => "Analysis",
            Self::Statistics => "Statistics",
            Self::ParetoValueChart => "Pareto value chart",
            Self::Headphones => "Headphones",
            Self::HeadphoneCatalog => "Catalogue",
            Self::HeadphoneRanking => "Headphone ranking",
            Self::HeadphoneEq => "Headphone EQ",
            Self::Settings => "Settings",
            Self::HelpAndLinks => "Help and links",
            Self::Explore => "Explore",
            Self::SearchSpeakers => "Search speakers",
            Self::SearchByBrandOrModel => "Search by brand or model",
            Self::FiltersAndSort => "Filters and sort",
            Self::Appearance => "Appearance",
            Self::Theme => "Theme",
            Self::Language => "Language",
            Self::AutoFromAppearance => "Auto (from Appearance)",
        }
    }

    const fn french(self) -> &'static str {
        match self {
            Self::Browse => "Catalogue",
            Self::Compare => "Comparer",
            Self::Speakers => "Enceintes",
            Self::SimilarSpeakers => "Enceintes similaires",
            Self::SpeakerRanking => "Classement des enceintes",
            Self::SpeakerEq => "Égalisation enceintes",
            Self::Analysis => "Analyse",
            Self::Statistics => "Statistiques",
            Self::ParetoValueChart => "Graphique de Pareto",
            Self::Headphones => "Casques",
            Self::HeadphoneCatalog => "Catalogue",
            Self::HeadphoneRanking => "Classement des casques",
            Self::HeadphoneEq => "Égalisation casques",
            Self::Settings => "Réglages",
            Self::HelpAndLinks => "Aide et liens",
            Self::Explore => "Explorer",
            Self::SearchSpeakers => "Rechercher des enceintes",
            Self::SearchByBrandOrModel => "Rechercher par marque ou modèle",
            Self::FiltersAndSort => "Filtres et tri",
            Self::Appearance => "Apparence",
            Self::Theme => "Thème",
            Self::Language => "Langue",
            Self::AutoFromAppearance => "Auto (depuis Apparence)",
        }
    }

    const fn german(self) -> &'static str {
        match self {
            Self::Browse => "Katalog",
            Self::Compare => "Vergleichen",
            Self::Speakers => "Lautsprecher",
            Self::SimilarSpeakers => "Ähnliche Lautsprecher",
            Self::SpeakerRanking => "Lautsprecher-Rangliste",
            Self::SpeakerEq => "Lautsprecher-EQ",
            Self::Analysis => "Analyse",
            Self::Statistics => "Statistik",
            Self::ParetoValueChart => "Pareto-Diagramm",
            Self::Headphones => "Kopfhörer",
            Self::HeadphoneCatalog => "Katalog",
            Self::HeadphoneRanking => "Kopfhörer-Rangliste",
            Self::HeadphoneEq => "Kopfhörer-EQ",
            Self::Settings => "Einstellungen",
            Self::HelpAndLinks => "Hilfe und Links",
            Self::Explore => "Erkunden",
            Self::SearchSpeakers => "Lautsprecher suchen",
            Self::SearchByBrandOrModel => "Nach Marke oder Modell suchen",
            Self::FiltersAndSort => "Filter und Sortierung",
            Self::Appearance => "Erscheinungsbild",
            Self::Theme => "Design",
            Self::Language => "Sprache",
            Self::AutoFromAppearance => "Auto (aus Erscheinungsbild)",
        }
    }

    const fn spanish(self) -> &'static str {
        match self {
            Self::Browse => "Catálogo",
            Self::Compare => "Comparar",
            Self::Speakers => "Altavoces",
            Self::SimilarSpeakers => "Altavoces similares",
            Self::SpeakerRanking => "Clasificación de altavoces",
            Self::SpeakerEq => "EQ de altavoces",
            Self::Analysis => "Análisis",
            Self::Statistics => "Estadísticas",
            Self::ParetoValueChart => "Gráfico de Pareto",
            Self::Headphones => "Auriculares",
            Self::HeadphoneCatalog => "Catálogo",
            Self::HeadphoneRanking => "Clasificación de auriculares",
            Self::HeadphoneEq => "EQ de auriculares",
            Self::Settings => "Ajustes",
            Self::HelpAndLinks => "Ayuda y enlaces",
            Self::Explore => "Explorar",
            Self::SearchSpeakers => "Buscar altavoces",
            Self::SearchByBrandOrModel => "Buscar por marca o modelo",
            Self::FiltersAndSort => "Filtros y orden",
            Self::Appearance => "Apariencia",
            Self::Theme => "Tema",
            Self::Language => "Idioma",
            Self::AutoFromAppearance => "Auto (desde Apariencia)",
        }
    }

    const fn japanese(self) -> &'static str {
        match self {
            Self::Browse => "カタログ",
            Self::Compare => "比較",
            Self::Speakers => "スピーカー",
            Self::SimilarSpeakers => "似たスピーカー",
            Self::SpeakerRanking => "スピーカーランキング",
            Self::SpeakerEq => "スピーカーEQ",
            Self::Analysis => "分析",
            Self::Statistics => "統計",
            Self::ParetoValueChart => "パレート図",
            Self::Headphones => "ヘッドホン",
            Self::HeadphoneCatalog => "カタログ",
            Self::HeadphoneRanking => "ヘッドホンランキング",
            Self::HeadphoneEq => "ヘッドホンEQ",
            Self::Settings => "設定",
            Self::HelpAndLinks => "ヘルプとリンク",
            Self::Explore => "探す",
            Self::SearchSpeakers => "スピーカーを検索",
            Self::SearchByBrandOrModel => "ブランドまたはモデルで検索",
            Self::FiltersAndSort => "フィルターと並び替え",
            Self::Appearance => "外観",
            Self::Theme => "テーマ",
            Self::Language => "言語",
            Self::AutoFromAppearance => "自動（外観から）",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Text;
    use gpui_ui_kit::i18n::Language;

    #[test]
    fn every_shell_string_is_translated() {
        let all = [
            Text::Browse,
            Text::Compare,
            Text::Speakers,
            Text::SimilarSpeakers,
            Text::SpeakerRanking,
            Text::SpeakerEq,
            Text::Analysis,
            Text::Statistics,
            Text::ParetoValueChart,
            Text::Headphones,
            Text::HeadphoneCatalog,
            Text::HeadphoneRanking,
            Text::HeadphoneEq,
            Text::Settings,
            Text::HelpAndLinks,
            Text::Explore,
            Text::SearchSpeakers,
            Text::SearchByBrandOrModel,
            Text::FiltersAndSort,
            Text::Appearance,
            Text::Theme,
            Text::Language,
            Text::AutoFromAppearance,
        ];
        for text in all {
            for language in Language::all() {
                assert!(!text.get(*language).is_empty(), "{text:?} in {language:?}");
            }
            // "Catalogue" is spelled the same in English and French.
            if !matches!(text, Text::Browse | Text::HeadphoneCatalog) {
                assert_ne!(text.get(Language::French), text.get(Language::English));
            }
        }
        assert_eq!(Text::Browse.get(Language::French), "Catalogue");
        assert_eq!(Text::Settings.get(Language::Japanese), "設定");
    }
}
