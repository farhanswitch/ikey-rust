use actix_cors::Cors;
use actix_web::{middleware::Logger, web, App, HttpResponse, HttpServer, Result};
use chrono::{DateTime, Utc};
// use log::info;
use serde::{Deserialize, Serialize};
use sqlx::{postgres::PgPoolOptions, PgPool};
use uuid::Uuid;

// ===== Models =====

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow)]
struct Folder {
    id: Uuid,
    name: String,
    parent_id: Option<Uuid>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, sqlx::FromRow)]
struct Entry {
    id: Uuid,
    folder_id: Uuid,
    title: String,
    url: Option<String>,
    username: Option<String>,
    password: String,
    notes: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
struct FolderWithPath {
    id: Uuid,
    name: String,
    parent_id: Option<Uuid>,
    level: i32,
    path: String,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
struct EntryWithFolder {
    id: Uuid,
    title: String,
    url: Option<String>,
    username: Option<String>,
    password: String,
    notes: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    folder_name: String,
    folder_id: Uuid,
}

// ===== Request/Response DTOs =====

#[derive(Debug, Deserialize)]
struct CreateFolderRequest {
    name: String,
    parent_id: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
struct UpdateFolderRequest {
    name: Option<String>,
    parent_id: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
struct CreateEntryRequest {
    folder_id: Uuid,
    title: String,
    url: Option<String>,
    username: Option<String>,
    password: String,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UpdateEntryRequest {
    folder_id: Option<Uuid>,
    title: Option<String>,
    url: Option<String>,
    username: Option<String>,
    password: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Serialize)]
struct ApiResponse<T> {
    success: bool,
    data: Option<T>,
    message: Option<String>,
}

// ===== Folder Handlers =====

async fn create_folder(
    pool: web::Data<PgPool>,
    req: web::Json<CreateFolderRequest>,
) -> Result<HttpResponse> {
    let id = Uuid::now_v7();

    let folder = sqlx::query_as::<_, Folder>(
        "INSERT INTO folders (id, name, parent_id) VALUES ($1, $2, $3) RETURNING *",
    )
    .bind(id)
    .bind(&req.name)
    .bind(req.parent_id)
    .fetch_one(pool.get_ref())
    .await;

    match folder {
        Ok(folder) => Ok(HttpResponse::Created().json(ApiResponse {
            success: true,
            data: Some(folder),
            message: Some("Folder created successfully".to_string()),
        })),
        Err(e) => Ok(HttpResponse::BadRequest().json(ApiResponse::<Folder> {
            success: false,
            data: None,
            message: Some(format!("Failed to create folder: {}", e)),
        })),
    }
}

async fn get_all_folders(pool: web::Data<PgPool>) -> Result<HttpResponse> {
    let folders = sqlx::query_as::<_, FolderWithPath>(
        r#"
        WITH RECURSIVE folder_tree AS (
            SELECT id, name, parent_id, 0 AS level, name AS path, created_at, updated_at
            FROM folders
            WHERE parent_id IS NULL
            UNION ALL
            SELECT f.id, f.name, f.parent_id, ft.level + 1, 
                   ft.path || ' > ' || f.name, f.created_at, f.updated_at
            FROM folders f
            INNER JOIN folder_tree ft ON f.parent_id = ft.id
        )
        SELECT * FROM folder_tree ORDER BY path
        "#,
    )
    .fetch_all(pool.get_ref())
    .await;

    match folders {
        Ok(folders) => Ok(HttpResponse::Ok().json(ApiResponse {
            success: true,
            data: Some(folders),
            message: None,
        })),
        Err(e) => Ok(HttpResponse::InternalServerError().json(
            ApiResponse::<Vec<FolderWithPath>> {
                success: false,
                data: None,
                message: Some(format!("Failed to fetch folders: {}", e)),
            },
        )),
    }
}

async fn get_folder_by_id(pool: web::Data<PgPool>, id: web::Path<Uuid>) -> Result<HttpResponse> {
    let folder = sqlx::query_as::<_, Folder>("SELECT * FROM folders WHERE id = $1")
        .bind(id.into_inner())
        .fetch_one(pool.get_ref())
        .await;

    match folder {
        Ok(folder) => Ok(HttpResponse::Ok().json(ApiResponse {
            success: true,
            data: Some(folder),
            message: None,
        })),
        Err(_) => Ok(HttpResponse::NotFound().json(ApiResponse::<Folder> {
            success: false,
            data: None,
            message: Some("Folder not found".to_string()),
        })),
    }
}

async fn update_folder(
    pool: web::Data<PgPool>,
    id: web::Path<Uuid>,
    req: web::Json<UpdateFolderRequest>,
) -> Result<HttpResponse> {
    let folder_id = id.into_inner();

    // Check if folder exists
    let exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM folders WHERE id = $1)")
            .bind(folder_id)
            .fetch_one(pool.get_ref())
            .await
            .unwrap_or(false);

    if !exists {
        return Ok(HttpResponse::NotFound().json(ApiResponse::<Folder> {
            success: false,
            data: None,
            message: Some("Folder not found".to_string()),
        }));
    }

    // Build dynamic update query
    let mut query = "UPDATE folders SET updated_at = CURRENT_TIMESTAMP".to_string();
    let mut params_count = 1;

    if req.name.is_some() {
        params_count += 1;
        query.push_str(&format!(", name = ${}", params_count));
    }

    if let Some(_) = req.parent_id {
        params_count += 1;
        query.push_str(&format!(", parent_id = ${}", params_count));
    }

    query.push_str(&format!(" WHERE id = $1 RETURNING *"));

    let mut q = sqlx::query_as::<_, Folder>(&query).bind(folder_id);

    if let Some(ref name) = req.name {
        q = q.bind(name);
    }

    if let Some(parent_id) = req.parent_id {
        q = q.bind(parent_id);
    }

    let folder = q.fetch_one(pool.get_ref()).await;

    match folder {
        Ok(folder) => Ok(HttpResponse::Ok().json(ApiResponse {
            success: true,
            data: Some(folder),
            message: Some("Folder updated successfully".to_string()),
        })),
        Err(e) => Ok(HttpResponse::BadRequest().json(ApiResponse::<Folder> {
            success: false,
            data: None,
            message: Some(format!("Failed to update folder: {}", e)),
        })),
    }
}

async fn delete_folder(pool: web::Data<PgPool>, id: web::Path<Uuid>) -> Result<HttpResponse> {
    let result = sqlx::query("DELETE FROM folders WHERE id = $1")
        .bind(id.into_inner())
        .execute(pool.get_ref())
        .await;

    match result {
        Ok(res) => {
            if res.rows_affected() > 0 {
                Ok(HttpResponse::Ok().json(ApiResponse::<()> {
                    success: true,
                    data: None,
                    message: Some("Folder deleted successfully".to_string()),
                }))
            } else {
                Ok(HttpResponse::NotFound().json(ApiResponse::<()> {
                    success: false,
                    data: None,
                    message: Some("Folder not found".to_string()),
                }))
            }
        }
        Err(e) => Ok(HttpResponse::BadRequest().json(ApiResponse::<()> {
            success: false,
            data: None,
            message: Some(format!("Failed to delete folder: {}", e)),
        })),
    }
}

// ===== Entry Handlers =====

async fn create_entry(
    pool: web::Data<PgPool>,
    req: web::Json<CreateEntryRequest>,
) -> Result<HttpResponse> {
    let id = Uuid::now_v7();

    // TODO: Encrypt password before storing
    let encrypted_password = &req.password; // Replace with actual encryption

    let entry = sqlx::query_as::<_, Entry>(
        "INSERT INTO entries (id, folder_id, title, url, username, password, notes) 
         VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING *",
    )
    .bind(id)
    .bind(req.folder_id)
    .bind(&req.title)
    .bind(&req.url)
    .bind(&req.username)
    .bind(encrypted_password)
    .bind(&req.notes)
    .fetch_one(pool.get_ref())
    .await;

    match entry {
        Ok(entry) => Ok(HttpResponse::Created().json(ApiResponse {
            success: true,
            data: Some(entry),
            message: Some("Entry created successfully".to_string()),
        })),
        Err(e) => Ok(HttpResponse::BadRequest().json(ApiResponse::<Entry> {
            success: false,
            data: None,
            message: Some(format!("Failed to create entry: {}", e)),
        })),
    }
}

async fn get_entries_by_folder(
    pool: web::Data<PgPool>,
    folder_id: web::Path<Uuid>,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> Result<HttpResponse> {
    let include_subfolders = query
        .get("include_subfolders")
        .and_then(|v| v.parse::<bool>().ok())
        .unwrap_or(false);

    let entries = if include_subfolders {
        sqlx::query_as::<_, Entry>(
            r#"
            WITH RECURSIVE folder_hierarchy AS (
                SELECT id FROM folders WHERE id = $1
                UNION ALL
                SELECT f.id 
                FROM folders f
                INNER JOIN folder_hierarchy fh ON f.parent_id = fh.id
            )
            SELECT e.* 
            FROM entries e
            INNER JOIN folder_hierarchy fh ON e.folder_id = fh.id
            ORDER BY e.created_at DESC
            "#,
        )
        .bind(folder_id.into_inner())
        .fetch_all(pool.get_ref())
        .await
    } else {
        sqlx::query_as::<_, Entry>(
            "SELECT * FROM entries WHERE folder_id = $1 ORDER BY created_at DESC",
        )
        .bind(folder_id.into_inner())
        .fetch_all(pool.get_ref())
        .await
    };

    match entries {
        Ok(entries) => Ok(HttpResponse::Ok().json(ApiResponse {
            success: true,
            data: Some(entries),
            message: None,
        })),
        Err(e) => Ok(
            HttpResponse::InternalServerError().json(ApiResponse::<Vec<Entry>> {
                success: false,
                data: None,
                message: Some(format!("Failed to fetch entries: {}", e)),
            }),
        ),
    }
}

async fn get_entry_by_id(pool: web::Data<PgPool>, id: web::Path<Uuid>) -> Result<HttpResponse> {
    let entry = sqlx::query_as::<_, Entry>("SELECT * FROM entries WHERE id = $1")
        .bind(id.into_inner())
        .fetch_one(pool.get_ref())
        .await;

    match entry {
        Ok(entry) => Ok(HttpResponse::Ok().json(ApiResponse {
            success: true,
            data: Some(entry),
            message: None,
        })),
        Err(_) => Ok(HttpResponse::NotFound().json(ApiResponse::<Entry> {
            success: false,
            data: None,
            message: Some("Entry not found".to_string()),
        })),
    }
}

async fn search_entries(
    pool: web::Data<PgPool>,
    query: web::Query<std::collections::HashMap<String, String>>,
) -> Result<HttpResponse> {
    let keyword = match query.get("q") {
        Some(k) => k,
        None => {
            return Ok(
                HttpResponse::BadRequest().json(ApiResponse::<Vec<EntryWithFolder>> {
                    success: false,
                    data: None,
                    message: Some("Query parameter 'q' is required".to_string()),
                }),
            )
        }
    };

    let search_pattern = format!("%{}%", keyword);

    let entries = sqlx::query_as::<_, EntryWithFolder>(
        r#"
        SELECT 
            e.id, e.title, e.url, e.username, e.password, e.notes, 
            e.created_at, e.updated_at,
            f.name as folder_name, f.id as folder_id
        FROM entries e
        INNER JOIN folders f ON e.folder_id = f.id
        WHERE e.title ILIKE $1 
           OR e.username ILIKE $1
           OR e.url ILIKE $1
           OR e.notes ILIKE $1
        ORDER BY e.updated_at DESC
        "#,
    )
    .bind(&search_pattern)
    .fetch_all(pool.get_ref())
    .await;

    match entries {
        Ok(entries) => Ok(HttpResponse::Ok().json(ApiResponse {
            success: true,
            data: Some(entries),
            message: None,
        })),
        Err(e) => Ok(HttpResponse::InternalServerError().json(
            ApiResponse::<Vec<EntryWithFolder>> {
                success: false,
                data: None,
                message: Some(format!("Failed to search entries: {}", e)),
            },
        )),
    }
}

async fn update_entry(
    pool: web::Data<PgPool>,
    id: web::Path<Uuid>,
    req: web::Json<UpdateEntryRequest>,
) -> Result<HttpResponse> {
    let entry_id = id.into_inner();

    // Check if entry exists
    let exists =
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM entries WHERE id = $1)")
            .bind(entry_id)
            .fetch_one(pool.get_ref())
            .await
            .unwrap_or(false);

    if !exists {
        return Ok(HttpResponse::NotFound().json(ApiResponse::<Entry> {
            success: false,
            data: None,
            message: Some("Entry not found".to_string()),
        }));
    }

    // Build dynamic update query
    let mut query = "UPDATE entries SET updated_at = CURRENT_TIMESTAMP".to_string();
    let mut params_count = 1;

    if req.folder_id.is_some() {
        params_count += 1;
        query.push_str(&format!(", folder_id = ${}", params_count));
    }
    if req.title.is_some() {
        params_count += 1;
        query.push_str(&format!(", title = ${}", params_count));
    }
    if req.url.is_some() {
        params_count += 1;
        query.push_str(&format!(", url = ${}", params_count));
    }
    if req.username.is_some() {
        params_count += 1;
        query.push_str(&format!(", username = ${}", params_count));
    }
    if req.password.is_some() {
        params_count += 1;
        query.push_str(&format!(", password = ${}", params_count));
    }
    if req.notes.is_some() {
        params_count += 1;
        query.push_str(&format!(", notes = ${}", params_count));
    }

    query.push_str(&format!(" WHERE id = $1 RETURNING *"));

    let mut q = sqlx::query_as::<_, Entry>(&query).bind(entry_id);

    if let Some(folder_id) = req.folder_id {
        q = q.bind(folder_id);
    }
    if let Some(ref title) = req.title {
        q = q.bind(title);
    }
    if let Some(ref url) = req.url {
        q = q.bind(url);
    }
    if let Some(ref username) = req.username {
        q = q.bind(username);
    }
    if let Some(ref password) = req.password {
        // TODO: Encrypt password before storing
        q = q.bind(password);
    }
    if let Some(ref notes) = req.notes {
        q = q.bind(notes);
    }

    let entry = q.fetch_one(pool.get_ref()).await;

    match entry {
        Ok(entry) => Ok(HttpResponse::Ok().json(ApiResponse {
            success: true,
            data: Some(entry),
            message: Some("Entry updated successfully".to_string()),
        })),
        Err(e) => Ok(HttpResponse::BadRequest().json(ApiResponse::<Entry> {
            success: false,
            data: None,
            message: Some(format!("Failed to update entry: {}", e)),
        })),
    }
}

async fn delete_entry(pool: web::Data<PgPool>, id: web::Path<Uuid>) -> Result<HttpResponse> {
    let result = sqlx::query("DELETE FROM entries WHERE id = $1")
        .bind(id.into_inner())
        .execute(pool.get_ref())
        .await;

    match result {
        Ok(res) => {
            if res.rows_affected() > 0 {
                Ok(HttpResponse::Ok().json(ApiResponse::<()> {
                    success: true,
                    data: None,
                    message: Some("Entry deleted successfully".to_string()),
                }))
            } else {
                Ok(HttpResponse::NotFound().json(ApiResponse::<()> {
                    success: false,
                    data: None,
                    message: Some("Entry not found".to_string()),
                }))
            }
        }
        Err(e) => Ok(HttpResponse::BadRequest().json(ApiResponse::<()> {
            success: false,
            data: None,
            message: Some(format!("Failed to delete entry: {}", e)),
        })),
    }
}

// ===== Health Check =====

async fn health_check() -> Result<HttpResponse> {
    Ok(HttpResponse::Ok().json(serde_json::json!({
        "status": "healthy",
        "timestamp": Utc::now(),
    })))
}

// ===== Main =====

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    dotenv::dotenv().ok();
    env_logger::init_from_env(env_logger::Env::new().default_filter_or("info"));

    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    // let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");

    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&database_url)
        .await
        .expect("Failed to create pool");

    log::info!("Starting server at http://127.0.0.1:7111");

    HttpServer::new(move || {
        let cors = Cors::default()
            .allow_any_origin()
            .allow_any_method()
            .allow_any_header()
            .max_age(3600);

        App::new()
            .app_data(web::Data::new(pool.clone()))
            .wrap(cors)
            .wrap(Logger::default())
            // Health check
            .route("/health", web::get().to(health_check))
            // Folder routes
            .route("/api/folders", web::post().to(create_folder))
            .route("/api/folders", web::get().to(get_all_folders))
            .route("/api/folders/{id}", web::get().to(get_folder_by_id))
            .route("/api/folders/{id}", web::put().to(update_folder))
            .route("/api/folders/{id}", web::delete().to(delete_folder))
            // Entry routes
            .route("/api/entries", web::post().to(create_entry))
            .route("/api/entries/search", web::get().to(search_entries))
            .route("/api/entries/{id}", web::get().to(get_entry_by_id))
            .route("/api/entries/{id}", web::put().to(update_entry))
            .route("/api/entries/{id}", web::delete().to(delete_entry))
            .route(
                "/api/folders/{folder_id}/entries",
                web::get().to(get_entries_by_folder),
            )
    })
    .bind(("127.0.0.1", 7111))?
    .run()
    .await
}
