use hhzx_blog_api::{config::Config, database};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::from_env()?;
    let db = database::connect(&config.database_url).await?;
    database::bootstrap(&db, &config.database_url).await?;
    println!("数据库结构迁移已完成（versioned migrations + base RBAC）。");
    Ok(())
}
