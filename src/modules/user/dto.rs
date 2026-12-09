use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::FromRow;
use uuid::Uuid;
use validator::Validate;

fn deserialize_empty_string_as_none<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let opt = Option::<String>::deserialize(deserializer)?;
    Ok(opt.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }))
}

#[derive(Debug, Serialize, Deserialize, FromRow, Clone)]
pub struct UserResponse {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub phone: Option<String>,
    pub role: String,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize, Validate, Clone)]
pub struct CreateUserRequest {
    #[validate(length(
        min = 2,
        max = 100,
        message = "Name must be between 2 and 100 characters"
    ))]
    pub name: String,

    #[validate(email(message = "Invalid email format"))]
    pub email: String,

    #[serde(default, deserialize_with = "deserialize_empty_string_as_none")]
    #[validate(length(min = 10, max = 20, message = "Phone must be between 10 and 20 digits"))]
    pub phone: Option<String>,

    #[serde(default, deserialize_with = "deserialize_empty_string_as_none")]
    pub role: Option<String>,

    #[serde(default, deserialize_with = "deserialize_empty_string_as_none")]
    #[validate(length(min = 8, max = 100, message = "Password must be at least 8 characters"))]
    pub password: Option<String>,
}

#[derive(Debug, Deserialize, Validate, Clone)]
pub struct UpdateUserRequest {
    #[serde(default, deserialize_with = "deserialize_empty_string_as_none")]
    #[validate(length(
        min = 2,
        max = 100,
        message = "Name must be between 2 and 100 characters"
    ))]
    pub name: Option<String>,

    #[serde(default, deserialize_with = "deserialize_empty_string_as_none")]
    #[validate(email(message = "Invalid email format"))]
    pub email: Option<String>,

    #[serde(default, deserialize_with = "deserialize_empty_string_as_none")]
    #[validate(length(min = 10, max = 20, message = "Phone must be between 10 and 20 digits"))]
    pub phone: Option<String>,

    #[serde(default, deserialize_with = "deserialize_empty_string_as_none")]
    pub role: Option<String>,

    pub is_active: Option<bool>,
}

#[derive(Debug, Deserialize, Validate, Clone)]
pub struct UpdateProfileRequest {
    #[serde(default, deserialize_with = "deserialize_empty_string_as_none")]
    #[validate(length(
        min = 2,
        max = 100,
        message = "Name must be between 2 and 100 characters"
    ))]
    pub name: Option<String>,

    #[serde(default, deserialize_with = "deserialize_empty_string_as_none")]
    #[validate(length(min = 10, max = 20, message = "Phone must be between 10 and 20 digits"))]
    pub phone: Option<String>,
}

#[derive(Debug, Deserialize, Validate, Clone, Default)]
pub struct ListUsersQuery {
    #[validate(range(min = 1, message = "Page must be greater than or equal to 1"))]
    pub page: Option<u64>,

    #[validate(range(min = 1, max = 100, message = "Limit must be between 1 and 100"))]
    pub limit: Option<u64>,

    pub search: Option<String>,
    pub role: Option<String>,
    pub is_active: Option<bool>,
}

#[derive(Debug, Deserialize, Validate, Clone)]
pub struct UserPathParams {
    pub id: Uuid,
}

#[cfg(test)]
mod tests {
    use super::CreateUserRequest;
    use validator::Validate;

    #[test]
    fn test_create_user_request_empty_and_missing_phone_is_valid() {
        let with_empty_phone: CreateUserRequest = serde_json::from_str(
            r#"{
                "name": "Jane Doe",
                "email": "jane@example.com",
                "password": "password123",
                "role": "developer",
                "phone": ""
            }"#,
        )
        .expect("deserialize empty phone");
        assert!(with_empty_phone.phone.is_none());
        assert!(with_empty_phone.validate().is_ok());

        let without_phone: CreateUserRequest = serde_json::from_str(
            r#"{
                "name": "Jane Doe",
                "email": "jane@example.com",
                "password": "password123",
                "role": "developer"
            }"#,
        )
        .expect("deserialize missing phone");
        assert!(without_phone.phone.is_none());
        assert!(without_phone.validate().is_ok());
    }

    #[test]
    fn test_create_user_request_invalid_and_valid_phone() {
        let short_phone: CreateUserRequest = serde_json::from_str(
            r#"{
                "name": "Jane Doe",
                "email": "jane@example.com",
                "password": "password123",
                "phone": "12345"
            }"#,
        )
        .expect("deserialize short phone");
        assert!(short_phone.validate().is_err());

        let valid_phone: CreateUserRequest = serde_json::from_str(
            r#"{
                "name": "Jane Doe",
                "email": "jane@example.com",
                "password": "password123",
                "phone": "081234567890"
            }"#,
        )
        .expect("deserialize valid phone");
        assert_eq!(valid_phone.phone.as_deref(), Some("081234567890"));
        assert!(valid_phone.validate().is_ok());
    }
}
