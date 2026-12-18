//! Floating Apple Liquid Glass left sidebar: saved connections + filterable schema tree.

use pgnative_schema::model::relation::Relation;
use pgnative_schema::model::types::{Nullability, RelationKind};
use pgnative_schema::model::SchemaModel;
use rune::{
    col, el, icon, row, spacer, text, BackdropBlur, Color, Cursor, El, ScrollSpec, TextStyle, Tx,
};
use rune_kit::{Collapsible, ControlSize, Kit, TextInput};

use crate::ui::icons;
use crate::ui::theme::{Theme, SPRING_PRESS_DOWN, SPRING_PRESS_UP};
use crate::PgnativeApp;

/// Render the floating Apple Liquid Glass left sidebar (`18pt` continuous corners).
#[must_use]
pub fn view_explorer(s: &PgnativeApp, k: &Kit) -> El {
    let t = Theme::for_kit(k);
    let filter = s.ui_state.search.as_str();
    let lower = filter.to_ascii_lowercase();
    let filter_active = !filter.is_empty();

    let collapse_btn = row()
        .key("explorer-collapse-btn")
        .size(28.0, 28.0)
        .radius(999.0)
        .center()
        .hover_fill(t.hover_surface)
        .press_scale(0.94)
        .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
        .cursor(Cursor::Pointer)
        .role("button")
        .label("Collapse Explorer sidebar")
        .hit()
        .on_press(|app: &mut PgnativeApp| {
            app.explorer_open = false;
        })
        .child(
            icon(&icons::SIDEBAR_LEFT, 14.5)
                .color(t.text_secondary)
                .a11y_hidden(),
        );

    let header = row()
        .key("explorer-header")
        .w_full()
        .h(44.0)
        .px(14.0)
        .center_y()
        .child(
            text("pgNative")
                .key("brand-mark")
                .font(TextStyle::new(15.0, 600.0).lh(20.0))
                .color(t.text_primary),
        )
        .child(spacer())
        .child(collapse_btn);

    let search_input = TextInput::new(&s.explorer_filter)
        .label("Filter relations")
        .placeholder("Filter tables...")
        .width(None)
        .clear_button()
        .on_edit(|app: &mut PgnativeApp| &mut app.explorer_filter)
        .on_change(|app: &mut PgnativeApp, _| {
            app.ui_state.search.clone_from(&app.explorer_filter.text);
            app.bump_explorer();
        })
        .on_action(|app: &mut PgnativeApp, _| {
            app.explorer_filter.replace_text("");
            app.ui_state.search.clear();
            app.bump_explorer();
        })
        .build(k)
        .radius(999.0);

    let search_bar = col()
        .key("explorer-filter-wrap")
        .px(10.0)
        .pb(10.0)
        .child(search_input);

    let connections_section = build_connections_section(s, &t);

    let schemas_header = row()
        .key("explorer-schemas-header")
        .w_full()
        .px(10.0)
        .pt(8.0)
        .pb(4.0)
        .center_y()
        .child(
            text("EXPLORER")
                .font(TextStyle::new(11.0, 600.0).lh(14.0))
                .color(t.text_faint),
        );

    let body = match s.schema.as_deref() {
        None => {
            if s.active_connection.is_some() {
                col().key("explorer-empty").px(10.0).py(8.0).child(
                    text("Loading schema...")
                        .font(TextStyle::new(12.0, 400.0).lh(18.0))
                        .color(t.text_faint)
                        .wrap(),
                )
            } else {
                col()
                    .key("explorer-empty")
                    .px(10.0)
                    .py(8.0)
                    .gap(4.0)
                    .child(
                        text("Not connected")
                            .font(TextStyle::new(13.0, 500.0).lh(18.0))
                            .color(t.text_secondary),
                    )
                    .child(
                        text("Create or pick a connection to browse schemas.")
                            .font(TextStyle::new(12.0, 400.0).lh(17.0))
                            .color(t.text_faint)
                            .wrap(),
                    )
            }
        }
        Some(model) if model.relations().is_empty() && model.schemas().is_empty() => {
            col().key("explorer-no-rels").px(10.0).py(8.0).child(
                text("No relations found in this database.")
                    .font(TextStyle::new(12.0, 400.0).lh(18.0))
                    .color(t.text_faint)
                    .wrap(),
            )
        }
        Some(model) => build_schema_tree(s, k, model, &lower, filter_active),
    };

    let theme_label = if t.is_dark { "Light" } else { "Dark" };
    let theme_icon = if t.is_dark { &icons::SUN } else { &icons::MOON };
    let theme_pill = row()
        .key("sidebar-theme-pill")
        .h(28.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(999.0)
        .fill(t.field_bg)
        .hover_fill(t.hover_surface)
        .press_scale(0.96)
        .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("Switch to {theme_label} theme"))
        .hit()
        .on_press(|app: &mut PgnativeApp, tx: &mut Tx| app.toggle_theme(tx))
        .child(icon(theme_icon, 13.0).color(t.text_secondary).a11y_hidden())
        .child(
            text(theme_label)
                .font(TextStyle::new(12.0, 500.0).lh(16.0))
                .color(t.text_secondary),
        );

    let status_text = if s.active_connection.is_some() {
        "Connected"
    } else {
        "v0.1"
    };

    let footer = row()
        .key("explorer-footer")
        .w_full()
        .h(44.0)
        .px(12.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], t.border)
        .child(theme_pill)
        .child(spacer())
        .child(
            text(status_text)
                .font(TextStyle::new(11.0, 500.0).mono().lh(14.0))
                .color(t.text_faint),
        );

    col()
        .w(252.0)
        .h_full()
        .min_h(0.0)
        .radius(t.radius_card)
        .continuous_corners()
        .clip_rounded(t.radius_card)
        .backdrop_blur(BackdropBlur::new(24.0))
        .fill(t.glass_sidebar_bg)
        .gradient(t.glass_sheen_top, t.glass_sheen_bottom)
        .border(1.0, t.glass_rim)
        .shadow(6.0, 24.0, t.card_shadow)
        .box_shadow(t.inset_top_highlight())
        .child(header)
        .child(search_bar)
        .child(
            col()
                .key("explorer-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .px(6.0)
                .pb(10.0)
                .child(connections_section)
                .child(
                    col()
                        .px(8.0)
                        .py(6.0)
                        .a11y_hidden()
                        .child(el().w_full().h(1.0).fill(t.border)),
                )
                .child(schemas_header)
                .child(body),
        )
        .child(footer)
}

fn build_connections_section(s: &PgnativeApp, t: &Theme) -> El {
    let add_btn = row()
        .key("sidebar-new-conn-icon")
        .size(22.0, 22.0)
        .radius(999.0)
        .center()
        .hover_fill(t.hover_surface)
        .press_scale(0.92)
        .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
        .cursor(Cursor::Pointer)
        .role("button")
        .label("New Connection")
        .hit()
        .on_press(|app: &mut PgnativeApp| {
            app.open_new_connection_modal();
        })
        .child(
            icon(&icons::PLUS, 12.0)
                .color(t.text_secondary)
                .a11y_hidden(),
        );

    let mut section = col().key("sidebar-connections").w_full().gap(3.0).child(
        row()
            .key("sidebar-connections-header")
            .w_full()
            .px(10.0)
            .pt(2.0)
            .pb(2.0)
            .center_y()
            .child(
                text("CONNECTIONS")
                    .font(TextStyle::new(11.0, 600.0).lh(14.0))
                    .color(t.text_faint),
            )
            .child(spacer())
            .child(add_btn),
    );

    if s.saved_connections.is_empty() {
        let new_row = row()
            .key("sidebar-new-connection-row")
            .w_full()
            .h(32.0)
            .px(10.0)
            .gap(7.0)
            .center_y()
            .radius(t.radius_sm)
            .continuous_corners()
            .fill(t.field_bg)
            .hover_fill(t.hover_surface)
            .press_scale(0.97)
            .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
            .cursor(Cursor::Pointer)
            .role("button")
            .label("New Connection")
            .hit()
            .on_press(|app: &mut PgnativeApp| {
                app.open_new_connection_modal();
            })
            .child(icon(&icons::PLUS, 12.5).color(t.accent_text).a11y_hidden())
            .child(
                text("New Connection")
                    .font(TextStyle::new(12.5, 500.0).lh(16.0))
                    .color(t.accent_text),
            );
        return section.child(col().px(4.0).child(new_row));
    }

    let active_id_str = s.active_connection.map(|id| id.0.to_string());
    let mut list = col()
        .key("sidebar-connections-list")
        .w_full()
        .px(4.0)
        .gap(2.0);
    for saved in &s.saved_connections {
        let is_active = active_id_str.as_deref() == Some(saved.id.as_str())
            || s.active_connection_name
                .as_deref()
                .is_some_and(|n| n == saved.name || n.starts_with(&saved.name));
        let saved_clone = saved.clone();

        let item = row()
            .key(format!("sidebar-conn-{}", saved.id))
            .w_full()
            .h(30.0)
            .px(8.0)
            .gap(8.0)
            .center_y()
            .radius(t.radius_sm)
            .continuous_corners()
            .fill(if is_active {
                t.accent_dim
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(if is_active {
                t.accent_dim
            } else {
                t.hover_surface
            })
            .press_scale(0.98)
            .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
            .cursor(Cursor::Pointer)
            .role("button")
            .a11y_selected(is_active)
            .label(format!("Connect to {}", saved.name))
            .hit()
            .on_press(move |app: &mut PgnativeApp| {
                app.connect_saved(&saved_clone);
            })
            .child(
                el().size(7.0, 7.0)
                    .radius(3.5)
                    .fill(if is_active {
                        t.success
                    } else {
                        t.text_faint.alpha(0.5)
                    })
                    .a11y_hidden(),
            )
            .child(
                text(saved.name.as_str())
                    .font(TextStyle::new(12.5, if is_active { 600.0 } else { 500.0 }).lh(16.0))
                    .color(if is_active {
                        t.text_primary
                    } else {
                        t.text_secondary
                    })
                    .truncate(),
            )
            .child(spacer())
            .child(
                text(saved.dbname.as_str())
                    .font(TextStyle::new(11.0, 400.0).mono().lh(14.0))
                    .color(t.text_faint),
            );
        list = list.child(item);
    }

    section = section.child(list);
    section
}

fn build_schema_tree(
    s: &PgnativeApp,
    k: &Kit,
    model: &SchemaModel,
    lower: &str,
    filter_active: bool,
) -> El {
    let t = Theme::for_kit(k);
    let mut tree = col().key("explorer-tree").w_full().gap(2.0);
    let schemas = model.schemas();

    if schemas.is_empty() {
        let mut matched = 0usize;
        for rel in model
            .relations()
            .iter()
            .filter(|r| !filter_active || r.name.to_ascii_lowercase().contains(lower))
        {
            matched += 1;
            tree = tree.child(relation_node(s, k, model, "default", rel));
        }
        if matched == 0 && filter_active {
            tree = tree.child(
                col().px(8.0).py(6.0).child(
                    text("No matching relations.")
                        .font(TextStyle::new(12.0, 400.0).lh(16.0))
                        .color(t.text_faint),
                ),
            );
        }
        return tree;
    }

    let mut total_matches = 0usize;
    for schema in schemas {
        let rels: Vec<&Relation> = model
            .relations_in(schema.id)
            .iter()
            .filter_map(|id| model.relation(*id))
            .filter(|r| !filter_active || r.name.to_ascii_lowercase().contains(lower))
            .collect();

        if rels.is_empty() && filter_active {
            continue;
        }
        total_matches += rels.len();

        let schema_name = schema.name.clone();
        let is_open = filter_active || !s.collapsed_schemas.contains(&schema_name);
        let title = format!("{} ({})", schema.name, rels.len());

        let mut group = Collapsible::new(title, is_open)
            .key(format!("schema-{}", schema.name))
            .ghost()
            .control_size(ControlSize::Small)
            .arrow_start()
            .arrow_always()
            .on_toggle(move |app: &mut PgnativeApp| {
                if !app.collapsed_schemas.remove(&schema_name) {
                    app.collapsed_schemas.insert(schema_name.clone());
                }
                app.bump_explorer();
            });

        if rels.is_empty() {
            group = group.child(
                col().pl(20.0).py(3.0).child(
                    text("(empty)")
                        .font(TextStyle::new(11.5, 400.0).lh(16.0))
                        .color(t.text_faint),
                ),
            );
        } else {
            let mut rel_list = col().pl(6.0).gap(1.0);
            for rel in rels {
                rel_list = rel_list.child(relation_node(s, k, model, &schema.name, rel));
            }
            group = group.child(rel_list);
        }

        tree = tree.child(group.build(k).radius(t.radius_sm).continuous_corners());
    }

    if total_matches == 0 && filter_active {
        tree = tree.child(
            col().px(8.0).py(6.0).child(
                text("No matching relations.")
                    .font(TextStyle::new(12.0, 400.0).lh(16.0))
                    .color(t.text_faint),
            ),
        );
    }

    if !filter_active {
        let funcs = model.functions();
        if !funcs.is_empty() {
            let mut fn_list = col().pl(16.0).pr(6.0).py(2.0).gap(3.0);
            for func in funcs {
                fn_list = fn_list.child(
                    text(format!("{} -> {}", func.signature, func.return_type))
                        .font(TextStyle::new(11.0, 400.0).mono().lh(16.0))
                        .color(t.text_secondary)
                        .truncate(),
                );
            }
            let fn_group =
                Collapsible::new(format!("functions ({})", funcs.len()), s.functions_expanded)
                    .key("explorer-functions")
                    .ghost()
                    .control_size(ControlSize::Small)
                    .arrow_start()
                    .arrow_always()
                    .on_toggle(|app: &mut PgnativeApp| {
                        app.functions_expanded = !app.functions_expanded;
                        app.bump_explorer();
                    })
                    .child(fn_list)
                    .build(k)
                    .radius(t.radius_sm)
                    .continuous_corners();
            tree = tree.child(fn_group);
        }
    }

    tree
}

fn relation_node(
    s: &PgnativeApp,
    k: &Kit,
    model: &SchemaModel,
    schema_name: &str,
    rel: &Relation,
) -> El {
    let t = Theme::for_kit(k);
    let rel_icon = match rel.kind {
        RelationKind::Table | RelationKind::ForeignTable => &icons::TABLE,
        RelationKind::View | RelationKind::MaterializedView => &icons::VIEW,
    };
    let rel_key = format!("{schema_name}.{}", rel.name);
    let is_open = s.expanded_relations.contains(&rel_key);
    let toggle_key = rel_key.clone();

    let leading_icon = icon(rel_icon, 13.0).color(t.text_faint).a11y_hidden();

    let schema_for_query = schema_name.to_owned();
    let rel_for_query = rel.name.clone();
    let quick_query_btn = row()
        .key(format!("rel-query-{rel_key}"))
        .size(22.0, 22.0)
        .radius(999.0)
        .center()
        .hover_fill(t.hover_surface)
        .press_scale(0.92)
        .press_motion(SPRING_PRESS_DOWN, SPRING_PRESS_UP)
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("Select rows from {rel_key}"))
        .hit()
        .on_press(move |app: &mut PgnativeApp| {
            app.quick_select_relation(&schema_for_query, &rel_for_query);
        })
        .child(
            icon(&icons::ARROW_UP_RIGHT, 11.5)
                .color(t.text_faint)
                .a11y_hidden(),
        );

    let mut col_list = col().pl(18.0).pr(6.0).py(3.0).gap(2.0);
    if rel.columns.is_empty() {
        col_list = col_list.child(
            text("(no columns)")
                .font(TextStyle::new(11.5, 400.0).lh(16.0))
                .color(t.text_faint),
        );
    } else {
        for col_def in &rel.columns {
            let is_pk = rel
                .primary_key
                .as_ref()
                .is_some_and(|pk| pk.columns.contains(&col_def.id));
            let ty = model.type_name(col_def.ty).unwrap_or("?");
            let ty_display = if col_def.nullability == Nullability::NotNull {
                ty.to_owned()
            } else {
                format!("{ty}?")
            };

            let mut col_row = row()
                .w_full()
                .px(6.0)
                .py(2.0)
                .gap(5.0)
                .radius(t.radius_sm)
                .continuous_corners()
                .hover_fill(t.hover_surface)
                .center_y()
                .child(
                    text(col_def.name.as_str())
                        .font(TextStyle::new(12.0, 400.0).mono().lh(17.0))
                        .color(t.text_primary)
                        .truncate(),
                );

            if is_pk {
                col_row = col_row.child(
                    icon(&icons::KEY, 11.0)
                        .color(t.text_secondary)
                        .a11y_hidden(),
                );
            }

            col_row = col_row.child(spacer()).child(
                text(ty_display)
                    .font(TextStyle::new(11.5, 400.0).mono().lh(17.0))
                    .color(t.text_faint),
            );

            col_list = col_list.child(col_row);
        }
    }

    Collapsible::new(rel.name.as_str(), is_open)
        .key(format!("rel-{rel_key}"))
        .ghost()
        .control_size(ControlSize::Small)
        .arrow_start()
        .arrow_always()
        .leading(leading_icon)
        .trailing(quick_query_btn)
        .on_toggle(move |app: &mut PgnativeApp| {
            if !app.expanded_relations.remove(&toggle_key) {
                app.expanded_relations.insert(toggle_key.clone());
            }
            app.bump_explorer();
        })
        .child(col_list)
        .build(k)
        .radius(t.radius_sm)
        .continuous_corners()
}

/// Filter relation names in `model` case-insensitively by substring.
#[must_use]
pub fn filter_relations<'a>(model: &'a SchemaModel, filter: &str) -> Vec<&'a str> {
    let lower = filter.to_ascii_lowercase();
    model
        .relations()
        .iter()
        .filter(|r| filter.is_empty() || r.name.to_ascii_lowercase().contains(&lower))
        .map(|r| r.name.as_str())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pgnative_schema::model::{
        build::Builder,
        relation::Relation,
        schema::Schema,
        types::{Id, Oid, RelationKind},
    };

    #[test]
    fn filter() {
        let mut b = Builder::new();
        let sid = b.add_schema(Schema {
            id: Id(0),
            name: "public".into(),
            comment: None,
        });
        b.add_relation(Relation {
            id: Id(0),
            schema: sid,
            oid: Oid(1),
            name: "users".into(),
            kind: RelationKind::Table,
            columns: vec![],
            primary_key: None,
            unique_keys: vec![],
            foreign_keys_out: vec![],
            foreign_keys_in: vec![],
            comment: None,
        });
        let m = b.build();
        assert_eq!(filter_relations(&m, "us").len(), 1);
    }
}
