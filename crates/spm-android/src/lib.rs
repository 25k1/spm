#![forbid(unsafe_code)]

pub mod session;

use std::cell::Cell;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

use jni::errors::{Error, ThrowRuntimeExAndDefault};
use jni::objects::{JByteArray, JClass, JObject, JString};
use jni::strings::JNIString;
use jni::sys::{jboolean, jint, jlong};
use jni::{Env, EnvUnowned, JValue, jni_mangle, jni_sig, jni_str};
use spm::{Outcome, Sink, StopHandle, WordPosition};

use session::{Session, Utf16Words, catalog, voice_list};

#[derive(Debug)]
struct Handle {
    session: Mutex<Session>,
    stop: StopHandle,
}

static HANDLES: Mutex<Vec<Option<Arc<Handle>>>> = Mutex::new(Vec::new());

fn handles() -> MutexGuard<'static, Vec<Option<Arc<Handle>>>> {
    HANDLES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn handle(id: jlong) -> Result<Arc<Handle>, String> {
    let index = usize::try_from(id).ok().and_then(|i| i.checked_sub(1));
    index.and_then(|i| handles().get(i).cloned().flatten()).ok_or_else(|| "the engine is closed".to_owned())
}

fn session(handle: &Handle) -> Result<MutexGuard<'_, Session>, String> {
    match handle.session.try_lock() {
        Ok(session) => Ok(session),
        Err(TryLockError::Poisoned(poisoned)) => Ok(poisoned.into_inner()),
        Err(TryLockError::WouldBlock) => Err("the engine is speaking".to_owned()),
    }
}

fn fail<T>(env: &mut Env<'_>, message: &str) -> Result<T, Error> {
    env.throw_new(jni_str!("java/lang/IllegalArgumentException"), JNIString::new(message))?;
    Err(Error::JavaException)
}

fn checked<T>(env: &mut Env<'_>, result: Result<T, String>) -> Result<T, Error> {
    result.or_else(|message| fail(env, &message))
}

#[jni_mangle("org.gozaltech.speakingmouse.tts.Native")]
#[must_use]
pub fn version<'local>(mut env: EnvUnowned<'local>, _class: JClass<'local>) -> JString<'local> {
    env.with_env(|env| JString::from_str(env, spm::VERSION)).resolve::<ThrowRuntimeExAndDefault>()
}

#[jni_mangle("org.gozaltech.speakingmouse.tts.Native")]
#[must_use]
pub fn voices<'local>(mut env: EnvUnowned<'local>, _class: JClass<'local>) -> JString<'local> {
    env.with_env(|env| JString::from_str(env, voice_list())).resolve::<ThrowRuntimeExAndDefault>()
}

#[jni_mangle("org.gozaltech.speakingmouse.tts.Native")]
#[must_use]
pub fn settings<'local>(mut env: EnvUnowned<'local>, _class: JClass<'local>) -> JString<'local> {
    env.with_env(|env| JString::from_str(env, catalog())).resolve::<ThrowRuntimeExAndDefault>()
}

#[jni_mangle("org.gozaltech.speakingmouse.tts.Native")]
#[must_use]
pub fn check_dictionary<'local>(mut env: EnvUnowned<'local>, _class: JClass<'local>, text: JString<'local>) -> jint {
    env.with_env(|env| {
        let text = text.try_to_string(env)?;
        let entries = checked(env, session::check_dictionary(&text))?;
        Ok::<_, Error>(jint::try_from(entries).unwrap_or(jint::MAX))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[jni_mangle("org.gozaltech.speakingmouse.tts.Native")]
#[must_use]
pub fn open<'local>(mut env: EnvUnowned<'local>, _class: JClass<'local>, pack: JByteArray<'local>) -> jlong {
    env.with_env(|env| {
        let bytes = env.convert_byte_array(&pack)?;
        let session = checked(env, Session::open(bytes))?;
        let handle = Some(Arc::new(Handle { session: Mutex::new(session), stop: StopHandle::new() }));
        let mut all = handles();
        let index = if let Some(free) = all.iter().position(Option::is_none) {
            all[free] = handle;
            free
        } else {
            all.push(handle);
            all.len() - 1
        };
        Ok::<_, Error>(jlong::try_from(index + 1).unwrap_or_default())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[jni_mangle("org.gozaltech.speakingmouse.tts.Native")]
pub fn close<'local>(mut env: EnvUnowned<'local>, _class: JClass<'local>, engine: jlong) {
    env.with_env(|_| -> Result<(), Error> {
        let taken = usize::try_from(engine).ok().and_then(|i| i.checked_sub(1)).and_then(|i| handles().get_mut(i).and_then(Option::take));
        if let Some(handle) = taken {
            handle.stop.stop();
        }
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}

#[jni_mangle("org.gozaltech.speakingmouse.tts.Native")]
pub fn stop<'local>(mut env: EnvUnowned<'local>, _class: JClass<'local>, engine: jlong) {
    env.with_env(|_| -> Result<(), Error> {
        if let Ok(handle) = handle(engine) {
            handle.stop.stop();
        }
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}

fn deliver(env: &Env<'_>, buffer: &JByteArray<'_>, callback: &JObject<'_>, bytes: &[i8]) -> Result<bool, Error> {
    buffer.set_region(env, 0, bytes)?;
    let length = jint::try_from(bytes.len()).map_err(|_| Error::JniCall(jni::errors::JniError::InvalidArguments))?;
    env.with_local_frame(1, |env| env.call_method(callback, jni_str!("audio"), jni_sig!("(I)Z"), &[JValue::Int(length)])?.z())
}

fn announce(env: &Env<'_>, callback: &JObject<'_>, name: &str, sample: u64) -> Result<(), Error> {
    env.with_local_frame(2, |env| {
        let name = JString::from_str(env, name)?;
        let sample = i64::try_from(sample).unwrap_or(i64::MAX);
        env.call_method(callback, jni_str!("mark"), jni_sig!("(Ljava/lang/String;J)V"), &[JValue::Object(&name), JValue::Long(sample)])?;
        Ok(())
    })
}

fn announce_word(env: &Env<'_>, callback: &JObject<'_>, sample: u64, (start, end): (i32, i32)) -> Result<(), Error> {
    let sample = i64::try_from(sample).unwrap_or(i64::MAX);
    env.with_local_frame(1, |env| {
        env.call_method(callback, jni_str!("word"), jni_sig!("(JII)V"), &[JValue::Long(sample), JValue::Int(start), JValue::Int(end)])?;
        Ok(())
    })
}

#[jni_mangle("org.gozaltech.speakingmouse.tts.Native")]
#[must_use]
pub fn speak<'local>(
    mut env: EnvUnowned<'local>,
    _class: JClass<'local>,
    engine: jlong,
    text: JString<'local>,
    ssml: jboolean,
    settings: JString<'local>,
    speech_rate: jint,
    buffer: JByteArray<'local>,
    callback: JObject<'local>,
) -> jboolean {
    env.with_env(|env| {
        let handle = checked(env, handle(engine))?;
        let (text, settings) = (text.try_to_string(env)?, settings.try_to_string(env)?);
        let samples = buffer.len(env)? / 2;
        if samples == 0 {
            return fail(env, "the buffer holds no sample");
        }
        let mut session = checked(env, session(&handle))?;
        let shared: &Env<'_> = env;
        let failure = Cell::new(None);
        let mut bytes = Vec::with_capacity(samples * 2);
        let mut audio = |chunk: &[i16]| {
            for piece in chunk.chunks(samples) {
                bytes.clear();
                bytes.extend(piece.iter().flat_map(|s| s.to_le_bytes()).map(|b| i8::from_ne_bytes([b])));
                match deliver(shared, &buffer, &callback, &bytes) {
                    Ok(true) => {}
                    Ok(false) => return false,
                    Err(e) => {
                        failure.set(Some(e));
                        return false;
                    }
                }
            }
            true
        };
        let mut mark = |name: &str, sample: u64| {
            if let Err(e) = announce(shared, &callback, name, sample) {
                failure.set(Some(e));
            }
        };
        let words = (!ssml).then(|| Utf16Words::new(&text));
        let mut word = |position: &WordPosition| {
            if let Some(range) = words.as_ref().and_then(|w| w.range(position))
                && let Err(e) = announce_word(shared, &callback, position.sample, range)
            {
                failure.set(Some(e));
            }
        };
        let mut sink = Sink::new(&mut audio).marks(&mut mark);
        if !ssml {
            sink = sink.words(&mut word);
        }
        let spoken = session.speak(&text, ssml, &settings, speech_rate, &handle.stop, sink);
        drop(session);
        if let Some(e) = failure.take() {
            return Err(e);
        }
        Ok(checked(env, spoken)? == Outcome::Completed)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[jni_mangle("org.gozaltech.speakingmouse.tts.Native")]
#[must_use]
pub fn add_dictionary<'local>(mut env: EnvUnowned<'local>, _class: JClass<'local>, engine: jlong, text: JString<'local>) -> jint {
    env.with_env(|env| {
        let handle = checked(env, handle(engine))?;
        let text = text.try_to_string(env)?;
        let added = session(&handle).and_then(|mut s| s.add_dictionary(&text));
        let entries = checked(env, added)?;
        Ok::<_, Error>(jint::try_from(entries).unwrap_or(jint::MAX))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[jni_mangle("org.gozaltech.speakingmouse.tts.Native")]
pub fn clear_dictionaries<'local>(mut env: EnvUnowned<'local>, _class: JClass<'local>, engine: jlong) {
    env.with_env(|env| {
        let handle = checked(env, handle(engine))?;
        let cleared = session(&handle).map(|mut s| s.clear_dictionaries());
        checked(env, cleared)
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}
