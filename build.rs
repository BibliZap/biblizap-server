use static_files::resource_dir;

fn main() -> std::io::Result<()> {
    // Re-trigger builds when static assets or SQL migrations change so compile-time macros re-expand.
    change_detection::ChangeDetection::path("./frontend/dist")
        .path("./migrations")
        .path("./migrations_sqlite")
        .generate();
    resource_dir("./frontend/dist").build()
}
