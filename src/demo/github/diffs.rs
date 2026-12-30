//! The patches of the pull requests, as GitHub sends them.

pub const AUDIT: &str = "\
@@ -12,3 +12,8 @@ pub fn routes() -> Router {
     Router::new()
         .route(\"/invoices\", get(list_invoices))
+        .route(\"/invoices/{id}/audit\", get(audit_log))
 }
+
+async fn audit_log(Path(id): Path<InvoiceId>, admin: Admin) -> Result<Json<Vec<Entry>>> {
+    Ok(Json(admin.store.audit_entries(id).await?))
+}
";

pub const EXPORT: &str = "\
@@ -51,5 +51,5 @@ fn write_header(out: &mut Writer) -> Result<()> {
     let header = [
-        \"customer\",
+        \"customer_ref\",
         \"amount\",
         \"currency\",
     ];
";

pub const EXPORT_TEST: &str = "\
@@ -12,3 +12,3 @@ fn the_header_of_the_export_names_every_column_like_the_api() {
     let header = export_header();
-    assert_eq!(header[0], \"customer\");
+    assert_eq!(header[0], \"customer_ref\");
 }
";

pub const RETRY: &str = "\
@@ -38,3 +38,10 @@ impl Sender {
     async fn deliver(&self, hook: Hook) -> Result<()> {
-        self.send(&hook).await
+        for attempt in 0..self.max_retries {
+            if self.send(&hook).await.is_ok() {
+                return Ok(());
+            }
+            sleep(self.backoff(attempt)).await;
+        }
+        self.alerts.raise(Alert::WebhookFailed(hook.id)).await;
+        Err(Error::RetriesExhausted)
     }
";

/// Only the last commit of it.
pub const RETRY_SINCE: &str = "\
@@ -42,5 +42,6 @@ impl Sender {
             }
             sleep(self.backoff(attempt)).await;
         }
+        self.alerts.raise(Alert::WebhookFailed(hook.id)).await;
         Err(Error::RetriesExhausted)
     }
";

pub const RETRY_TEST: &str = "\
@@ -38 +38,8 @@ mod support;
 use support::{hook, sender, FlakyServer};
+
+#[tokio::test]
+async fn a_failed_webhook_is_sent_again() {
+    let server = FlakyServer::failing(2);
+    sender(&server).deliver(hook()).await.expect(\"delivered\");
+    assert_eq!(server.calls(), 3);
+}
";

pub const SHARED_CONFIG: &str = "\
@@ -4 +4,2 @@ [http]
-timeout_seconds = 10
+timeout_seconds = 30
+max_retries = 5
";

pub const DATE: &str = "\
@@ -21,3 +21,3 @@ pub fn parse_date(text: &str, zone: &TimeZone) -> Result<Timestamp> {
     let local: DateTime = text.parse()?;
-    Ok(local.to_timestamp(zone.offset_now())?)
+    Ok(local.to_zoned(zone.clone())?.timestamp())
 }
";

pub const TOKEN: &str = "\
@@ -63,3 +63,6 @@ impl TokenStore {
     async fn refresh(&self) -> Result<Token> {
-        self.client.renew().await
+        let new = self.client.renew().await?;
+        *self.token.write() = new.clone();
+        let _ = self.save(&new).await;
+        Ok(new)
     }
";

pub const RATE_LIMIT: &str = "\
@@ -0,0 +1,14 @@
+//! Refuses clients that ask too often.
+
+pub struct RateLimit {
+    per_minute: u32,
+}
+
+impl RateLimit {
+    pub fn allows(&self, asked: u32) -> Result<()> {
+        if asked < self.per_minute {
+            return Ok(());
+        }
+        Err(Error::TooManyRequests)
+    }
+}
";

pub const WITH_RATE_LIMIT: &str = "\
@@ -1,3 +1,4 @@
 mod auth;
+mod limit;
 mod router;
 mod server;
";

pub const IMPORT_FILE: &str = "src/import.rs";

/// As the closed pull request has it.
pub const IMPORT: &str = "\
@@ -27,5 +27,5 @@ pub fn import_customers(file: &Path) -> Result<Report> {
     for row in rows(file)? {
-        let customer = parse(&row)?;
+        let customer = parse(&row).map_err(|error| error.in_row(row.number))?;
         store.save(customer)?;
     }
     Ok(report)
";

/// With the marks of a merge, which name the newest commit of the branch and that of the main
/// branch.
pub const IMPORT_IN_CONFLICT: &str = "\
@@ -27,5 +27,9 @@ pub fn import_customers(file: &Path) -> Result<Report> {
     for row in rows(file)? {
+<<<<<<< 6ab3f07d92e1c84b5d70a6e3f8129c4db05e7a31
+        let customer = parse(&row).map_err(|error| error.in_row(row.number))?;
+=======
         let customer = parse(&row).or_else(|error| report.skip(&row, error))?;
+>>>>>>> 4f06d3ab97e15c28b0d6f4e8a1c7359280be6d4f
         store.save(customer)?;
     }
     Ok(report)
";
