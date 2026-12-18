//! `pgnative schema` — list schemas/relations, describe tables, and list functions.

use std::collections::HashSet;
use std::path::Path;

use pgnative_schema::model::relation::Relation;
use pgnative_schema::model::types::{Editability, Nullability, RelationKind, SchemaId};
use pgnative_schema::model::SchemaModel;
use serde::Serialize;

use crate::cli::{Cli, OutputFormat, RelationKindFilter, SchemaCommand};
use crate::commands::table::parse_table_identifier;
use crate::connect;
use crate::error::CliError;
use crate::output;

#[derive(Debug, Serialize)]
struct RelationSummary {
    schema: String,
    name: String,
    kind: String,
    column_count: usize,
    has_primary_key: bool,
}

#[derive(Debug, Serialize)]
struct SchemaListOut {
    schemas: Vec<String>,
    relations: Vec<RelationSummary>,
}

#[derive(Debug, Serialize)]
struct ColumnDescribe {
    name: String,
    #[serde(rename = "type")]
    type_name: String,
    nullable: bool,
    default: Option<String>,
    is_primary_key: bool,
}

#[derive(Debug, Serialize)]
struct UniqueKeyDescribe {
    name: Option<String>,
    columns: Vec<String>,
}

#[derive(Debug, Serialize)]
struct ForeignKeyDescribe {
    name: Option<String>,
    columns: Vec<String>,
    referenced_schema: String,
    referenced_table: String,
    referenced_columns: Vec<String>,
}

#[derive(Debug, Serialize)]
struct TableDescribeOut {
    schema: String,
    name: String,
    kind: String,
    editable: bool,
    columns: Vec<ColumnDescribe>,
    primary_key: Vec<String>,
    unique_keys: Vec<UniqueKeyDescribe>,
    foreign_keys: Vec<ForeignKeyDescribe>,
}

#[derive(Debug, Serialize)]
struct FunctionSummary {
    schema: String,
    signature: String,
    return_type: String,
}

#[derive(Debug, Serialize)]
struct FunctionsListOut {
    functions: Vec<FunctionSummary>,
    count: usize,
}

pub async fn run(
    cli: &Cli,
    action: &SchemaCommand,
    db_path: &Path,
    format: OutputFormat,
) -> Result<(), CliError> {
    let target = connect::resolve_target(cli, db_path)?;
    let mut session = connect::connect_target(&target).await?;

    let _ = pgnative_db::introspection::prepare_session(&session.client).await;
    let model = pgnative_db::introspection::introspect(&session.client)
        .await
        .map_err(|e| CliError::query(format!("schema introspection failed: {e}")))?;
    session.abort_driver();

    match action {
        SchemaCommand::List { schema, kind } => {
            render_list(&model, schema.as_deref(), *kind, format)
        }
        SchemaCommand::Describe { table } => render_describe(&model, table, format),
        SchemaCommand::Functions { schema } => render_functions(&model, schema.as_deref(), format),
    }
}

fn kind_str(kind: RelationKind) -> &'static str {
    match kind {
        RelationKind::Table => "table",
        RelationKind::View => "view",
        RelationKind::MaterializedView => "mview",
        RelationKind::ForeignTable => "foreign",
    }
}

fn matches_kind(kind: RelationKind, filter: Option<RelationKindFilter>) -> bool {
    match filter {
        None => true,
        Some(RelationKindFilter::Table) => kind == RelationKind::Table,
        Some(RelationKindFilter::View) => kind == RelationKind::View,
        Some(RelationKindFilter::Mview) => kind == RelationKind::MaterializedView,
        Some(RelationKindFilter::Foreign) => kind == RelationKind::ForeignTable,
    }
}

fn schema_name_of(model: &SchemaModel, id: SchemaId) -> String {
    model
        .schemas()
        .iter()
        .find(|s| s.id == id)
        .map_or_else(|| "unknown".to_string(), |s| s.name.clone())
}

fn render_list(
    model: &SchemaModel,
    schema_filter: Option<&str>,
    kind_filter: Option<RelationKindFilter>,
    format: OutputFormat,
) -> Result<(), CliError> {
    let mut schemas: Vec<String> = model
        .schemas()
        .iter()
        .filter(|s| schema_filter.is_none_or(|f| s.name == f))
        .map(|s| s.name.clone())
        .collect();
    schemas.sort();

    let mut relations = Vec::new();
    for s in model.schemas() {
        if let Some(filter) = schema_filter {
            if s.name != filter {
                continue;
            }
        }
        for &rel_id in model.relations_in(s.id) {
            if let Some(rel) = model.relation(rel_id) {
                if !matches_kind(rel.kind, kind_filter) {
                    continue;
                }
                relations.push(RelationSummary {
                    schema: s.name.clone(),
                    name: rel.name.clone(),
                    kind: kind_str(rel.kind).to_string(),
                    column_count: rel.columns.len(),
                    has_primary_key: rel.primary_key.is_some(),
                });
            }
        }
    }
    relations.sort_by(|a, b| a.schema.cmp(&b.schema).then_with(|| a.name.cmp(&b.name)));

    match format {
        OutputFormat::Json => output::print_json_ok(&SchemaListOut { schemas, relations }),
        OutputFormat::Jsonl => output::print_jsonl(&relations),
        OutputFormat::Csv | OutputFormat::Table => {
            let headers = vec![
                "schema".into(),
                "name".into(),
                "kind".into(),
                "column_count".into(),
                "has_primary_key".into(),
            ];
            let rows: Vec<Vec<String>> = relations
                .iter()
                .map(|r| {
                    vec![
                        r.schema.clone(),
                        r.name.clone(),
                        r.kind.clone(),
                        r.column_count.to_string(),
                        r.has_primary_key.to_string(),
                    ]
                })
                .collect();
            output::print_tabular(format, &headers, &rows)
        }
    }
}

fn find_relation<'a>(
    model: &'a SchemaModel,
    raw_table: &str,
) -> Result<(String, &'a Relation), CliError> {
    let (schema_opt, table_name) = parse_table_identifier(raw_table)?;
    if let Some(schema_name) = schema_opt {
        let schema = model
            .schema_named(&schema_name)
            .ok_or_else(|| CliError::query(format!("schema '{schema_name}' not found")))?;
        for &rel_id in model.relations_in(schema.id) {
            if let Some(rel) = model.relation(rel_id) {
                if rel.name == table_name {
                    return Ok((schema_name, rel));
                }
            }
        }
        return Err(CliError::query(format!(
            "relation '{schema_name}.{table_name}' not found"
        )));
    }

    // Prefer `public` when unqualified, then fall back to any matching schema.
    if let Some(public) = model.schema_named("public") {
        for &rel_id in model.relations_in(public.id) {
            if let Some(rel) = model.relation(rel_id) {
                if rel.name == table_name {
                    return Ok(("public".to_string(), rel));
                }
            }
        }
    }
    for rel in model.relations() {
        if rel.name == table_name {
            return Ok((schema_name_of(model, rel.schema), rel));
        }
    }
    Err(CliError::query(format!(
        "relation '{table_name}' not found"
    )))
}

fn render_describe(
    model: &SchemaModel,
    raw_table: &str,
    format: OutputFormat,
) -> Result<(), CliError> {
    let (schema_name, rel) = find_relation(model, raw_table)?;

    let pk_ids: HashSet<_> = rel
        .primary_key
        .as_ref()
        .map_or_default(|pk| pk.columns.iter().copied().collect());

    let primary_key: Vec<String> = rel.primary_key.as_ref().map_or_default(|pk| {
        pk.columns
            .iter()
            .filter_map(|&cid| rel.column_by_id(cid).map(|c| c.name.clone()))
            .collect()
    });

    let columns: Vec<ColumnDescribe> = rel
        .columns
        .iter()
        .map(|c| ColumnDescribe {
            name: c.name.clone(),
            type_name: model.type_name(c.ty).unwrap_or("unknown").to_string(),
            nullable: c.nullability == Nullability::Nullable,
            default: c.default_expr.clone(),
            is_primary_key: pk_ids.contains(&c.id),
        })
        .collect();

    let unique_keys: Vec<UniqueKeyDescribe> = rel
        .unique_keys
        .iter()
        .map(|uk| UniqueKeyDescribe {
            name: uk.name.clone(),
            columns: uk
                .columns
                .iter()
                .filter_map(|&cid| rel.column_by_id(cid).map(|c| c.name.clone()))
                .collect(),
        })
        .collect();

    let foreign_keys: Vec<ForeignKeyDescribe> = rel
        .foreign_keys_out
        .iter()
        .map(|fk| {
            let ref_rel = model.relation(fk.referenced_relation);
            let referenced_schema = ref_rel.map_or_else(
                || "unknown".to_string(),
                |r| schema_name_of(model, r.schema),
            );
            let referenced_table =
                ref_rel.map_or_else(|| "unknown".to_string(), |r| r.name.clone());
            let referenced_columns = fk
                .referenced
                .iter()
                .filter_map(|&cid| {
                    ref_rel.and_then(|r| r.column_by_id(cid).map(|c| c.name.clone()))
                })
                .collect();
            let fk_cols = fk
                .referencing
                .iter()
                .filter_map(|&cid| rel.column_by_id(cid).map(|c| c.name.clone()))
                .collect();
            ForeignKeyDescribe {
                name: fk.name.clone(),
                columns: fk_cols,
                referenced_schema,
                referenced_table,
                referenced_columns,
            }
        })
        .collect();

    let out = TableDescribeOut {
        schema: schema_name,
        name: rel.name.clone(),
        kind: kind_str(rel.kind).to_string(),
        editable: rel.editability() != Editability::Disabled,
        columns,
        primary_key,
        unique_keys,
        foreign_keys,
    };

    match format {
        OutputFormat::Json => output::print_json_ok(&out),
        OutputFormat::Jsonl => output::print_jsonl(&out.columns),
        OutputFormat::Csv | OutputFormat::Table => {
            let headers = vec![
                "name".into(),
                "type".into(),
                "nullable".into(),
                "default".into(),
                "is_primary_key".into(),
            ];
            let rows: Vec<Vec<String>> = out
                .columns
                .iter()
                .map(|c| {
                    vec![
                        c.name.clone(),
                        c.type_name.clone(),
                        c.nullable.to_string(),
                        c.default.clone().unwrap_or_default(),
                        c.is_primary_key.to_string(),
                    ]
                })
                .collect();
            output::print_tabular(format, &headers, &rows)
        }
    }
}

fn render_functions(
    model: &SchemaModel,
    schema_filter: Option<&str>,
    format: OutputFormat,
) -> Result<(), CliError> {
    let mut functions = Vec::new();
    for s in model.schemas() {
        if let Some(filter) = schema_filter {
            if s.name != filter {
                continue;
            }
        }
        for &fn_id in model.functions_in(s.id) {
            if let Some(f) = model.function(fn_id) {
                functions.push(FunctionSummary {
                    schema: s.name.clone(),
                    signature: f.signature.clone(),
                    return_type: f.return_type.clone(),
                });
            }
        }
    }
    functions.sort_by(|a, b| {
        a.schema
            .cmp(&b.schema)
            .then_with(|| a.signature.cmp(&b.signature))
    });

    match format {
        OutputFormat::Json => output::print_json_ok(&FunctionsListOut {
            count: functions.len(),
            functions,
        }),
        OutputFormat::Jsonl => output::print_jsonl(&functions),
        OutputFormat::Csv | OutputFormat::Table => {
            let headers = vec!["schema".into(), "signature".into(), "return_type".into()];
            let rows: Vec<Vec<String>> = functions
                .iter()
                .map(|f| vec![f.schema.clone(), f.signature.clone(), f.return_type.clone()])
                .collect();
            output::print_tabular(format, &headers, &rows)
        }
    }
}
