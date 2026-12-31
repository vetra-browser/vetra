use gpui::{IntoElement, ScrollHandle, SharedString, div, prelude::*, px};
use vetra_core::{
    FindBarPosition, Language, SearchEngineCatalog, SearchEngineDraft, SearchEngineValidationError,
};

use super::types::{
    FindBarPositionSelectHandler, SearchEngineEditorField, SearchEngineEditorView,
    SearchEngineFieldClearHandler, SearchEngineFieldMouseDownHandler, SearchEngineFieldView,
    SearchEngineIdHandler, SearchEngineItemView, find_bar_position_label,
};
use super::{
    GroupResetSpec, render_group_header_with_reset, render_section_heading, settings_row_collapse,
};
use crate::pages::SelectDismissHandler;
use crate::widgets::{
    AnimatedCollapse, ClickHandler, SearchEngineEditorSpec, SearchEngineFieldBinding,
    SearchEngineListCard, SearchEngineListRowSpec, Select, SelectOption, SettingRow,
    SettingToggleRow, SmoothScrollHandle, UiPalette,
};

#[expect(
    clippy::struct_excessive_bools,
    reason = "flat search section visibility and find-in-page toggle flags"
)]
pub(super) struct SearchSectionInput {
    pub palette: UiPalette,
    pub language: Language,
    pub visible: bool,
    pub overlay_scrollbars: bool,
    pub search_engines: SearchEngineCatalog,
    pub list_scroll: ScrollHandle,
    pub list_smooth_scroll: SmoothScrollHandle,
    pub items: Vec<SearchEngineItemView>,
    pub editor: SearchEngineEditorView,
    pub matched_engine_ids: Vec<String>,
    pub show_find_bar_position: bool,
    pub show_find_toggle_on_shortcut: bool,
    pub find_bar_position: FindBarPosition,
    pub find_bar_position_select_open: bool,
    pub find_in_page_toggle_on_shortcut: bool,
}

pub(super) struct SearchSectionActions {
    pub inspect_search_engine: SearchEngineIdHandler,
    pub set_default_search_engine: SearchEngineIdHandler,
    pub start_add_search_engine: ClickHandler,
    pub restore_default_search_engines: ClickHandler,
    pub field_mouse_down: SearchEngineFieldMouseDownHandler,
    pub clear_field: SearchEngineFieldClearHandler,
    pub delete_search_engine: ClickHandler,
    pub cancel_search_engine_edit: ClickHandler,
    pub save_search_engine_edit: ClickHandler,
    pub toggle_find_bar_position_select: ClickHandler,
    pub dismiss_find_bar_position_select: SelectDismissHandler,
    pub select_find_bar_position: FindBarPositionSelectHandler,
    pub toggle_find_in_page_toggle_on_shortcut: ClickHandler,
    pub reset_find_in_page: ClickHandler,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "per-field validation error flags for the search engine editor"
)]
struct SearchEngineValidationUi {
    helper_text: SharedString,
    helper_is_error: bool,
    name_invalid: bool,
    keyword_invalid: bool,
    url_invalid: bool,
}

fn resolve_validation_ui<T>(
    validation: Result<T, SearchEngineValidationError>,
    editor: &SearchEngineEditorView,
    language: Language,
) -> SearchEngineValidationUi {
    let s = language.strings();
    let default_hint = || SearchEngineValidationUi {
        helper_text: SharedString::from(s.settings_search_engine_url_hint),
        helper_is_error: false,
        name_invalid: false,
        keyword_invalid: false,
        url_invalid: false,
    };
    match validation {
        Ok(_) => default_hint(),
        Err(SearchEngineValidationError::EmptyName) => {
            if !editor.is_adding || editor.submit_attempted {
                SearchEngineValidationUi {
                    helper_text: SharedString::from(s.settings_search_engine_err_empty_name),
                    helper_is_error: true,
                    name_invalid: !editor.name.focused || editor.submit_attempted,
                    keyword_invalid: false,
                    url_invalid: false,
                }
            } else {
                default_hint()
            }
        }
        Err(SearchEngineValidationError::KeywordContainsWhitespace) => SearchEngineValidationUi {
            helper_text: SharedString::from(s.settings_search_engine_err_keyword_spaces),
            helper_is_error: true,
            name_invalid: false,
            keyword_invalid: true,
            url_invalid: false,
        },
        Err(SearchEngineValidationError::DuplicateKeyword {
            keyword,
            conflicting_name,
        }) => SearchEngineValidationUi {
            helper_text: SharedString::from(
                language.format_search_engine_duplicate_keyword(&keyword, &conflicting_name),
            ),
            helper_is_error: true,
            name_invalid: false,
            keyword_invalid: true,
            url_invalid: false,
        },
        Err(SearchEngineValidationError::EmptyUrl) => {
            if !editor.is_adding || editor.submit_attempted {
                SearchEngineValidationUi {
                    helper_text: SharedString::from(s.settings_search_engine_err_empty_url),
                    helper_is_error: true,
                    name_invalid: false,
                    keyword_invalid: false,
                    url_invalid: !editor.url.focused || editor.submit_attempted,
                }
            } else {
                default_hint()
            }
        }
        Err(SearchEngineValidationError::InvalidUrlScheme) => SearchEngineValidationUi {
            helper_text: SharedString::from(s.settings_search_engine_err_invalid_url),
            helper_is_error: true,
            name_invalid: false,
            keyword_invalid: false,
            url_invalid: !editor.url.focused || editor.submit_attempted,
        },
        Err(SearchEngineValidationError::MissingQueryPlaceholder) => SearchEngineValidationUi {
            helper_text: SharedString::from(s.settings_search_engine_err_missing_placeholder),
            helper_is_error: true,
            name_invalid: false,
            keyword_invalid: false,
            url_invalid: !editor.url.focused || editor.submit_attempted,
        },
    }
}

fn make_field_binding(
    field_kind: SearchEngineEditorField,
    view: SearchEngineFieldView,
    placeholder: &'static str,
    invalid: bool,
    on_mouse_down: &SearchEngineFieldMouseDownHandler,
    on_clear: &SearchEngineFieldClearHandler,
) -> SearchEngineFieldBinding {
    let down_cb = on_mouse_down.clone();
    let clear_cb = on_clear.clone();
    SearchEngineFieldBinding {
        value: SharedString::from(view.value),
        placeholder: SharedString::from(placeholder),
        focused: view.focused,
        invalid,
        cursor: view.cursor,
        selection: view.selection,
        caret_active_at: view.caret_active_at,
        text_line: view.text_line,
        text_origin_x: view.text_origin_x,
        on_mouse_down: Box::new(move |ev, window, cx| {
            down_cb(&(field_kind, ev.clone()), window, cx);
        }),
        on_clear: Some(Box::new(move |_, window, cx| {
            clear_cb(&field_kind, window, cx);
        })),
    }
}

struct EditorCallbacks<'a> {
    set_default: SearchEngineIdHandler,
    field_mouse_down: &'a SearchEngineFieldMouseDownHandler,
    clear_field: &'a SearchEngineFieldClearHandler,
    delete: ClickHandler,
    cancel: ClickHandler,
    save: ClickHandler,
}

fn resolve_editor_header_title(
    editor: &SearchEngineEditorView,
    search_engines: &SearchEngineCatalog,
    language: Language,
) -> SharedString {
    let s = language.strings();
    if editor.is_adding {
        let trimmed_name = editor.name.value.trim();
        if trimmed_name.is_empty() {
            SharedString::from(s.settings_search_engine_new_title)
        } else {
            SharedString::from(trimmed_name.to_string())
        }
    } else {
        SharedString::from(search_engines.get(&editor.inspected_id).map_or_else(
            || s.settings_search_engine_title.to_string(),
            |e| e.display_name(language).to_string(),
        ))
    }
}

fn build_editor_spec(
    editor: SearchEngineEditorView,
    search_engines: &SearchEngineCatalog,
    language: Language,
    callbacks: EditorCallbacks<'_>,
) -> SearchEngineEditorSpec {
    let s = language.strings();
    let editing_id_opt = (!editor.is_adding).then_some(editor.inspected_id.as_str());
    let draft = SearchEngineDraft {
        name: editor.name.value.clone(),
        keyword: editor.keyword.value.clone(),
        url_template: editor.url.value.clone(),
    };
    let validation = search_engines.validate_draft(editing_id_opt, &draft, language);
    let can_save = (editor.is_adding || editor.is_dirty) && validation.is_ok();
    let can_cancel = editor.is_adding || editor.is_dirty;
    let can_delete = !editor.is_adding && search_engines.can_remove();
    let val_ui = resolve_validation_ui(validation, &editor, language);
    let header_title = resolve_editor_header_title(&editor, search_engines, language);
    let is_default = !editor.is_adding && editor.inspected_id == search_engines.default_id();
    let inspected_id_for_default = editor.inspected_id;
    let on_set_default = callbacks.set_default;

    SearchEngineEditorSpec {
        is_adding: editor.is_adding,
        header_title,
        preview_favicon: editor.preview_favicon,
        preview_favicon_opacity: editor.preview_favicon_opacity,
        is_default,
        default_badge_label: SharedString::from(s.settings_search_engine_default_badge),
        set_default_label: SharedString::from(s.settings_search_engine_set_default),
        name_label: SharedString::from(s.settings_search_engine_name_label),
        name_field: make_field_binding(
            SearchEngineEditorField::Name,
            editor.name,
            s.settings_search_engine_name_placeholder,
            val_ui.name_invalid,
            callbacks.field_mouse_down,
            callbacks.clear_field,
        ),
        keyword_label: SharedString::from(s.settings_search_engine_keyword_label),
        keyword_field: make_field_binding(
            SearchEngineEditorField::Keyword,
            editor.keyword,
            s.settings_search_engine_keyword_placeholder,
            val_ui.keyword_invalid,
            callbacks.field_mouse_down,
            callbacks.clear_field,
        ),
        url_label: SharedString::from(s.settings_search_engine_url_label),
        url_field: make_field_binding(
            SearchEngineEditorField::Url,
            editor.url,
            s.settings_search_engine_url_placeholder,
            val_ui.url_invalid,
            callbacks.field_mouse_down,
            callbacks.clear_field,
        ),
        helper_text: val_ui.helper_text,
        helper_is_error: val_ui.helper_is_error,
        delete_label: SharedString::from(s.settings_search_engine_delete),
        can_delete,
        cancel_label: SharedString::from(s.settings_search_engine_cancel),
        can_cancel,
        save_label: SharedString::from(if editor.is_adding {
            s.settings_search_engine_add
        } else {
            s.settings_search_engine_save
        }),
        can_save,
        on_set_default: Box::new(move |_, window, cx| {
            on_set_default(&inspected_id_for_default, window, cx);
        }),
        on_delete: callbacks.delete,
        on_cancel: callbacks.cancel,
        on_save: callbacks.save,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "search engine row builder receives flat engine fields, palette, and callbacks"
)]
fn build_search_engine_row_spec(
    item: SearchEngineItemView,
    section_visible: bool,
    is_adding: bool,
    inspected_id: &str,
    default_engine_id: &str,
    matched_engine_ids: &[String],
    on_inspect: &SearchEngineIdHandler,
    on_set_default: &SearchEngineIdHandler,
) -> SearchEngineListRowSpec {
    let entry_id = item.id;
    let row_visible = !section_visible
        || item.is_closing_ghost
        || matched_engine_ids.iter().any(|id| id == &entry_id);
    let is_inspected = !is_adding && !item.is_closing_ghost && entry_id == inspected_id;
    let is_default_row = !item.is_closing_ghost && entry_id == default_engine_id;
    let (on_inspect_cb, on_default_cb): (Option<ClickHandler>, Option<ClickHandler>) =
        if item.is_closing_ghost {
            (None, None)
        } else {
            let inspect_rc = on_inspect.clone();
            let inspect_id = entry_id.clone();
            let def_rc = on_set_default.clone();
            let def_id = entry_id.clone();
            (
                Some(Box::new(move |_, window, cx| {
                    inspect_rc(&inspect_id, window, cx);
                })),
                Some(Box::new(move |_, window, cx| def_rc(&def_id, window, cx))),
            )
        };

    SearchEngineListRowSpec {
        id: SharedString::from(entry_id),
        title: SharedString::from(item.title),
        keyword: SharedString::from(item.keyword),
        favicon: item.favicon,
        favicon_opacity: item.favicon_opacity,
        inspected: is_inspected,
        is_default: is_default_row,
        visible: row_visible,
        transition_phase: item.transition_phase,
        on_inspect: on_inspect_cb,
        on_set_default: on_default_cb,
    }
}

fn build_find_bar_position_select(
    language: Language,
    position: FindBarPosition,
    open: bool,
    palette: &UiPalette,
    on_toggle: ClickHandler,
    on_dismiss: SelectDismissHandler,
    on_select: &FindBarPositionSelectHandler,
) -> Select {
    let mut control = Select::new("setting-find-bar-position-select", open)
        .palette(*palette)
        .on_toggle(on_toggle)
        .on_dismiss(on_dismiss);
    for candidate in FindBarPosition::ALL {
        let opt_id = SharedString::from(format!(
            "setting-find-bar-position-{}",
            candidate.config_key()
        ));
        let cb = on_select.clone();
        control = control.option(
            SelectOption::new(
                opt_id,
                find_bar_position_label(candidate, language),
                candidate == position,
            )
            .on_click(move |_, window, cx| cb(&candidate, window, cx)),
        );
    }
    control
}

struct FindInPageRowsSpec {
    palette: UiPalette,
    language: Language,
    show_position: bool,
    show_toggle_on_shortcut: bool,
    position: FindBarPosition,
    toggle_on_shortcut: bool,
    position_control: Select,
    on_toggle_shortcut: ClickHandler,
    on_reset: ClickHandler,
}

fn render_find_in_page_rows(spec: FindInPageRowsSpec) -> impl IntoElement + use<> {
    let palette = spec.palette;
    let s = spec.language.strings();
    let visible = spec.show_position || spec.show_toggle_on_shortcut;
    let is_custom = spec.position != FindBarPosition::default() || spec.toggle_on_shortcut;
    AnimatedCollapse::new("search-group-find-in-page", visible, move || {
        div()
            .w_full()
            .pb(px(10.0))
            .flex()
            .flex_col()
            .child(render_group_header_with_reset(
                s.settings_find_in_page_group,
                spec.language,
                &palette,
                GroupResetSpec {
                    reveal_id: "setting-find-in-page-reset-reveal",
                    button_id: "setting-find-in-page-reset",
                    is_custom,
                    on_reset: spec.on_reset,
                },
            ))
            .child(settings_row_collapse(
                "search-row-find-bar-position",
                spec.show_position,
                move || {
                    SettingRow::new(
                        "setting-find-bar-position",
                        s.settings_find_bar_position_title,
                        spec.position_control,
                    )
                    .description(s.settings_find_bar_position_description)
                    .palette(palette)
                },
            ))
            .child(settings_row_collapse(
                "search-row-find-toggle-on-shortcut",
                spec.show_toggle_on_shortcut,
                move || {
                    SettingToggleRow::new(
                        "setting-find-in-page-toggle-on-shortcut",
                        s.settings_find_toggle_on_shortcut_title,
                        spec.toggle_on_shortcut,
                    )
                    .description(s.settings_find_toggle_on_shortcut_description)
                    .palette(palette)
                    .on_click(spec.on_toggle_shortcut)
                },
            ))
    })
    .fast(true)
}

pub(super) fn render_search_section(
    input: SearchSectionInput,
    actions: SearchSectionActions,
) -> impl IntoElement {
    let palette = input.palette;
    let language = input.language;
    let s = language.strings();
    let default_engine_id = input.search_engines.default_id().to_string();
    let can_restore_engines = input.search_engines.has_modified_or_missing_builtins();
    let is_adding = input.editor.is_adding;
    let inspected_id = input.editor.inspected_id.clone();
    let show_search_engines = !input.matched_engine_ids.is_empty();

    let editor_spec = build_editor_spec(
        input.editor,
        &input.search_engines,
        language,
        EditorCallbacks {
            set_default: actions.set_default_search_engine.clone(),
            field_mouse_down: &actions.field_mouse_down,
            clear_field: &actions.clear_field,
            delete: actions.delete_search_engine,
            cancel: actions.cancel_search_engine_edit,
            save: actions.save_search_engine_edit,
        },
    );

    let mut search_engine_list = SearchEngineListCard::new(
        "setting-search-engine",
        s.settings_search_engine_title,
        s.settings_search_engine_restore_defaults,
        can_restore_engines,
        s.settings_search_engine_add,
        is_adding,
        input.list_scroll,
        input.list_smooth_scroll,
        editor_spec,
    )
    .description(s.settings_search_engine_description)
    .on_restore_defaults(actions.restore_default_search_engines)
    .on_start_add(actions.start_add_search_engine)
    .overlay_scrollbars(input.overlay_scrollbars)
    .palette(palette);

    for item in input.items {
        search_engine_list = search_engine_list.row(build_search_engine_row_spec(
            item,
            input.visible,
            is_adding,
            &inspected_id,
            &default_engine_id,
            &input.matched_engine_ids,
            &actions.inspect_search_engine,
            &actions.set_default_search_engine,
        ));
    }

    let position_control = build_find_bar_position_select(
        language,
        input.find_bar_position,
        input.find_bar_position_select_open,
        &palette,
        actions.toggle_find_bar_position_select,
        actions.dismiss_find_bar_position_select,
        &actions.select_find_bar_position,
    );
    let find_in_page_rows = render_find_in_page_rows(FindInPageRowsSpec {
        palette,
        language,
        show_position: input.show_find_bar_position,
        show_toggle_on_shortcut: input.show_find_toggle_on_shortcut,
        position: input.find_bar_position,
        toggle_on_shortcut: input.find_in_page_toggle_on_shortcut,
        position_control,
        on_toggle_shortcut: actions.toggle_find_in_page_toggle_on_shortcut,
        on_reset: actions.reset_find_in_page,
    });

    AnimatedCollapse::new("search-section-search", input.visible, move || {
        div()
            .w_full()
            .pb(px(12.0))
            .flex()
            .flex_col()
            .child(render_section_heading(s.settings_section_search, &palette))
            .child(
                AnimatedCollapse::new(
                    "search-row-search-engines",
                    show_search_engines,
                    move || div().w_full().pb(px(22.0)).child(search_engine_list),
                )
                .fast(true),
            )
            .child(find_in_page_rows)
    })
    .fast(true)
}
