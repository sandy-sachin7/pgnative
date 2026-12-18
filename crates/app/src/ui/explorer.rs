//! Schema tree explorer: filterable schemas, relations, columns, and functions.

use pgnative_schema::model::relation::Relation;
use pgnative_schema::model::types::{Nullability, RelationKind};
use pgnative_schema::model::SchemaModel;
use rune::{col, row, text, El, ScrollSpec, TextStyle};
use rune_kit::{Collapsible, ControlSize, Kit, TextInput};

use crate::PgnativeApp;

/// Render the left schema explorer sidebar.
#[must_use]
pub fn view_explorer(s: &PgnativeApp, k: &Kit) -> El {
    let t = crate::ui::theme::Theme::for_kit(k);
    let filter = s.ui_state.search.as_str();
    let lower = filter.to_ascii_lowercase();
    let filter_active = !filter.is_empty();

    let header = row()
        .key("explorer-header")
        .w_full()
        .px(12.0)
        .py(8.0)
        .center_y()
        .child(
            text("Explorer")
                .font(TextStyle::new(11.5, 600.0).lh(16.0))
                .color(t.text_secondary),
        );

    let search_bar = col().key("explorer-filter-wrap").px(10.0).pb(8.0).child(
        TextInput::new(&s.explorer_filter)
            .label("Filter relations")
            .placeholder("Filter tables and views...")
            .width(None)
            .clear_button()
            .on_edit(|app: &mut PgnativeApp| &mut app.explorer_filter)
            .on_change(|app: &mut PgnativeApp, _| {
                app.ui_state.search.clone_from(&app.explorer_filter.text);
            })
            .on_action(|app: &mut PgnativeApp, _| {
                app.explorer_filter.replace_text("");
                app.ui_state.search.clear();
            })
            .build(k),
    );

    let body = match s.schema.as_deref() {
        None => {
            let msg = if s.active_connection.is_some() {
                "Loading schema..."
            } else {
                "Not connected. Open Connections to browse schemas."
            };
            col().key("explorer-empty").px(12.0).py(10.0).child(
                text(msg)
                    .font(TextStyle::new(12.0, 400.0).lh(18.0))
                    .color(t.text_faint)
                    .wrap(),
            )
        }
        Some(model) if model.relations().is_empty() && model.schemas().is_empty() => {
            col().key("explorer-no-rels").px(12.0).py(10.0).child(
                text("No relations found in this database.")
                    .font(TextStyle::new(12.0, 400.0).lh(18.0))
                    .color(t.text_faint)
                    .wrap(),
            )
        }
        Some(model) => build_schema_tree(s, k, model, &lower, filter_active),
    };

    col()
        .key("explorer-panel")
        .w(250.0)
        .h_full()
        .min_h(0.0)
        .fill(t.panel)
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
                .child(body),
        )
}

fn build_schema_tree(
    s: &PgnativeApp,
    k: &Kit,
    model: &SchemaModel,
    lower: &str,
    filter_active: bool,
) -> El {
    let t = crate::ui::theme::Theme::for_kit(k);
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
            let mut rel_list = col().pl(10.0).gap(1.0);
            for rel in rels {
                rel_list = rel_list.child(relation_node(s, k, model, &schema.name, rel));
            }
            group = group.child(rel_list);
        }

        tree = tree.child(group.build(k));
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
            let mut fn_list = col().pl(16.0).gap(2.0);
            for func in funcs {
                fn_list = fn_list.child(
                    text(format!("{} -> {}", func.signature, func.return_type))
                        .font(TextStyle::new(11.5, 400.0).mono().lh(16.0))
                        .color(t.text_secondary),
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
                    })
                    .child(fn_list)
                    .build(k);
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
    let t = crate::ui::theme::Theme::for_kit(k);
    let kind_label = match rel.kind {
        RelationKind::Table => "table",
        RelationKind::View => "view",
        RelationKind::MaterializedView => "mview",
        RelationKind::ForeignTable => "foreign",
    };
    let rel_key = format!("{schema_name}.{}", rel.name);
    let is_open = s.expanded_relations.contains(&rel_key);
    let toggle_key = rel_key.clone();
    let title = format!("{} [{}]", rel.name, kind_label);

    let mut col_list = col().pl(20.0).py(2.0).gap(2.0);
    if rel.columns.is_empty() {
        col_list = col_list.child(
            text("(no columns)")
                .font(TextStyle::new(11.5, 400.0).lh(16.0))
                .color(t.text_faint),
        );
    } else {
        for col_def in &rel.columns {
            let ty = model.type_name(col_def.ty).unwrap_or("?");
            let null_suffix = if col_def.nullability == Nullability::NotNull {
                ""
            } else {
                " null"
            };
            col_list = col_list.child(
                row()
                    .gap(4.0)
                    .center_y()
                    .child(
                        text(format!("{}:", col_def.name))
                            .font(TextStyle::new(11.5, 500.0).mono().lh(16.0))
                            .color(t.text_primary),
                    )
                    .child(
                        text(format!("{ty}{null_suffix}"))
                            .font(TextStyle::new(11.5, 400.0).mono().lh(16.0))
                            .color(t.text_secondary),
                    ),
            );
        }
    }

    Collapsible::new(title, is_open)
        .key(format!("rel-{rel_key}"))
        .ghost()
        .control_size(ControlSize::Small)
        .arrow_start()
        .arrow_always()
        .on_toggle(move |app: &mut PgnativeApp| {
            if !app.expanded_relations.remove(&toggle_key) {
                app.expanded_relations.insert(toggle_key.clone());
            }
        })
        .child(col_list)
        .build(k)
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
