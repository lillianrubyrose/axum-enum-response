use std::{io, string::FromUtf8Error};

use axum::{body::to_bytes, http::StatusCode, response::IntoResponse};
use axum_enum_response::EnumIntoResponse;

#[derive(EnumIntoResponse)]
enum TestResponse<T: serde::Serialize>
where
	T: Clone,
{
	#[status_code(404)]
	Number,
	#[status_code(NO_CONTENT)]
	EmptyTuple(),
	#[status_code(CONFLICT)]
	#[body("why" => "taken")]
	EmptyStruct {},
	#[status_code(INTERNAL_SERVER_ERROR)]
	#[body("something went wrong")]
	Hidden(#[from] io::Error),
	#[status_code(BAD_REQUEST)]
	Shown(
		#[from]
		#[key("reason")]
		FromUtf8Error,
	),
	#[status_code(OK)]
	Data(T),
}

async fn answer(response: TestResponse<Vec<u8>>) -> (StatusCode, String) {
	let response = response.into_response();
	let status = response.status();
	let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
	(status, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn every_shape_of_variant() {
	for (response, status, body) in [
		(TestResponse::Number, StatusCode::NOT_FOUND, ""),
		(TestResponse::EmptyTuple(), StatusCode::NO_CONTENT, ""),
		(TestResponse::EmptyStruct {}, StatusCode::CONFLICT, r#"{"why":"taken"}"#),
		(TestResponse::Data(vec![1, 2]), StatusCode::OK, "[1,2]"),
	] {
		assert_eq!(answer(response).await, (status, body.to_owned()));
	}
}

#[tokio::test]
async fn a_body_hides_what_the_error_says() {
	let error = io::Error::new(io::ErrorKind::Other, "password for db01 is wrong");
	assert_eq!(
		answer(error.into()).await,
		(
			StatusCode::INTERNAL_SERVER_ERROR,
			r#"{"error":"something went wrong"}"#.to_owned()
		)
	);
}

#[tokio::test]
async fn without_a_body_the_error_speaks() {
	let error = String::from_utf8(vec![255]).unwrap_err();
	let body = format!(r#"{{"reason":"{error}"}}"#);
	assert_eq!(answer(error.into()).await, (StatusCode::BAD_REQUEST, body));
}
