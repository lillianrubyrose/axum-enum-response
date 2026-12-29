use std::{
	io::{self, Write},
	sync::{Arc, Mutex},
};

use axum::response::IntoResponse;
use axum_enum_response::EnumIntoResponse;

#[derive(EnumIntoResponse)]
enum TestResponse {
	#[status_code(INTERNAL_SERVER_ERROR)]
	#[body("something went wrong")]
	#[log]
	Hidden(#[from] io::Error),
	#[status_code(INTERNAL_SERVER_ERROR)]
	#[log]
	Shown(#[from] std::fmt::Error),
	#[status_code(IM_A_TEAPOT)]
	#[log]
	Teapot,
	#[status_code(BAD_REQUEST)]
	Quiet(#[key("error")] &'static str),
}

#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<u8>>>);

impl Write for Lines {
	fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
		self.0.lock().unwrap().write(bytes)
	}

	fn flush(&mut self) -> io::Result<()> {
		Ok(())
	}
}

fn logged(response: TestResponse) -> String {
	let lines = Lines::default();
	let writer = lines.clone();
	let subscriber = tracing_subscriber::fmt()
		.with_writer(move || writer.clone())
		.with_ansi(false)
		.without_time()
		.finish();
	tracing::subscriber::with_default(subscriber, || response.into_response());
	let bytes = lines.0.lock().unwrap().clone();
	String::from_utf8(bytes).unwrap()
}

#[test]
fn logs_only_what_asks_for_it() {
	let error = io::Error::new(io::ErrorKind::Other, "password for db01 is wrong");
	let hidden = logged(error.into());
	assert!(hidden.contains("ERROR log: TestResponse::Hidden"), "{hidden}");
	assert!(hidden.contains("password for db01 is wrong"), "{hidden}");
	assert_eq!(
		logged(std::fmt::Error.into()).trim(),
		"ERROR log: TestResponse::Shown error=Error"
	);
	assert_eq!(logged(TestResponse::Teapot).trim(), "ERROR log: TestResponse::Teapot");
	assert_eq!(logged(TestResponse::Quiet("shh")), "");
}
