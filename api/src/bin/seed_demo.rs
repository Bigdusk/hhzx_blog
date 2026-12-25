use hhzx_blog_api::{config::Config, controller::settings_controller, database};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::from_env()?;
    let db = database::connect(&config.database_url).await?;
    database::bootstrap(&db, &config.database_url).await?;
    settings_controller::ensure_default_settings(&db).await?;
    database::seed_demo(&db).await?;
    println!("演示数据初始化完成：管理员 hhzx / Admin@123456，普通用户 user1 / User@123456");
    println!("请立即登录后台修改演示密码，切勿在生产环境使用演示账号。");
    Ok(())
}
