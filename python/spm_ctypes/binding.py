from __future__ import annotations

import ctypes
import os
import sys
import weakref
from collections.abc import Callable, Iterator
from ctypes import CFUNCTYPE, POINTER, Structure, c_char_p, c_int, c_int16, c_size_t, c_uint64, c_void_p
from dataclasses import dataclass
from enum import IntEnum
from typing import NamedTuple

SAMPLE_RATE = 22050
LIBRARY_NAME = "spmvoice.dll" if sys.platform == "win32" else "libspmvoice.so"

_OK = 0
_STOPPED = 1
_UNSET = 2
_UNKNOWN_SETTING = -3
_OUT_OF_RANGE = -4
_EVENT_AUDIO = 1

AudioHandler = Callable[[bytes], bool]
MarkHandler = Callable[[str, int], None]
LogHandler = Callable[["LogLevel", str], None]
SettingValue = int | bool | str | None


class Error(Exception):
	pass


class SettingError(Error, ValueError):
	pass


class LogLevel(IntEnum):
	DEBUG = 0
	INFO = 1
	WARNING = 2
	ERROR = 3


class SettingKind(IntEnum):
	INTEGER = 0
	BOOLEAN = 1
	VOICE = 2


@dataclass(frozen=True)
class SettingInfo:
	name: str
	description: str
	kind: SettingKind
	minimum: int
	maximum: int
	default: int | None


class VoiceInfo(NamedTuple):
	index: int
	id: str
	name: str


class Preset(NamedTuple):
	speed: int
	timbre: int
	melody: int | None


class Mark(NamedTuple):
	name: str
	sample: int


class _SettingInfo(Structure):
	_fields_ = [
		("name", c_char_p),
		("description", c_char_p),
		("kind", c_int),
		("minimum", c_int),
		("maximum", c_int),
		("has_default", c_int),
		("default_value", c_int),
	]


class _Event(Structure):
	_fields_ = [
		("kind", c_int),
		("samples", POINTER(c_int16)),
		("count", c_size_t),
		("name", c_char_p),
		("sample", c_uint64),
	]


_AudioCallback = CFUNCTYPE(c_int, c_void_p, POINTER(c_int16), c_size_t)
_MarkCallback = CFUNCTYPE(None, c_void_p, c_char_p, c_uint64)
_LogCallback = CFUNCTYPE(None, c_void_p, c_int, c_char_p)

_SIGNATURES = {
	"spm_version": (c_char_p, []),
	"spm_last_error": (c_char_p, []),
	"spm_set_log": (c_int, [_LogCallback, c_void_p, c_int]),
	"spm_voice_count": (c_int, []),
	"spm_voice_id": (c_char_p, [c_int]),
	"spm_voice_name": (c_char_p, [c_int]),
	"spm_setting_count": (c_int, []),
	"spm_setting_at": (c_int, [c_int, POINTER(_SettingInfo)]),
	"spm_setting_find": (c_int, [c_char_p]),
	"spm_settings_new": (c_void_p, []),
	"spm_settings_clone": (c_void_p, [c_void_p]),
	"spm_settings_free": (None, [c_void_p]),
	"spm_settings_set": (c_int, [c_void_p, c_char_p, c_int]),
	"spm_settings_get": (c_int, [c_void_p, c_char_p, POINTER(c_int)]),
	"spm_settings_reset": (c_int, [c_void_p, c_char_p]),
	"spm_utterance_new": (c_void_p, []),
	"spm_utterance_from_ssml": (c_void_p, [c_char_p]),
	"spm_utterance_free": (None, [c_void_p]),
	"spm_utterance_text": (c_int, [c_void_p, c_char_p]),
	"spm_utterance_mark": (c_int, [c_void_p, c_char_p]),
	"spm_utterance_spell": (c_int, [c_void_p, c_char_p]),
	"spm_utterance_pause": (c_int, [c_void_p, c_int]),
	"spm_utterance_set": (c_int, [c_void_p, c_char_p, c_int]),
	"spm_utterance_reset": (c_int, [c_void_p, c_char_p]),
	"spm_utterance_adjust": (c_int, [c_void_p, c_char_p, c_int]),
	"spm_utterance_push": (c_int, [c_void_p]),
	"spm_utterance_pop": (c_int, [c_void_p]),
	"spm_dictionary_parse": (c_void_p, [c_char_p]),
	"spm_dictionary_load": (c_void_p, [c_char_p]),
	"spm_dictionary_free": (None, [c_void_p]),
	"spm_dictionary_size": (c_int, [c_void_p]),
	"spm_engine_new": (c_void_p, [c_char_p]),
	"spm_engine_free": (None, [c_void_p]),
	"spm_engine_stop": (None, [c_void_p]),
	"spm_engine_preset": (c_int, [c_void_p, c_int, POINTER(c_int), POINTER(c_int), POINTER(c_int)]),
	"spm_engine_stress": (c_char_p, [c_void_p, c_char_p]),
	"spm_engine_reset_state": (c_int, [c_void_p]),
	"spm_engine_add_dictionary": (c_int, [c_void_p, c_void_p]),
	"spm_engine_clear_dictionaries": (c_int, [c_void_p]),
	"spm_engine_speak": (c_int, [c_void_p, c_void_p, c_void_p, _AudioCallback, _MarkCallback, c_void_p]),
	"spm_engine_start": (c_void_p, [c_void_p, c_void_p, c_void_p]),
	"spm_stream_next": (c_int, [c_void_p, POINTER(_Event)]),
	"spm_stream_outcome": (c_int, [c_void_p]),
	"spm_stream_free": (None, [c_void_p]),
}


def _default_library() -> str:
	here = os.path.dirname(os.path.abspath(__file__))
	architecture = "x64" if ctypes.sizeof(ctypes.c_void_p) == 8 else "x86"
	specific = os.path.join(here, architecture, LIBRARY_NAME)
	return specific if os.path.isfile(specific) else os.path.join(here, LIBRARY_NAME)


def _utf8(text: str) -> bytes:
	return text.encode("utf-8", "replace")


class Library:
	_loaded: dict[str, Library] = {}

	def __init__(self, path: str | os.PathLike[str]) -> None:
		self.path = os.path.abspath(path)
		self._dll = ctypes.CDLL(self.path)
		for name, (restype, argtypes) in _SIGNATURES.items():
			function = getattr(self._dll, name)
			function.restype = restype
			function.argtypes = argtypes
		self._log_callback: _LogCallback | None = None
		self.version = self._dll.spm_version().decode("ascii")
		self.voices = [
			VoiceInfo(i, self._dll.spm_voice_id(i).decode("ascii"), self._dll.spm_voice_name(i).decode("utf-8"))
			for i in range(self._dll.spm_voice_count())
		]
		self.settings = [self._setting_info(i) for i in range(self._dll.spm_setting_count())]
		self._settings_by_name = {info.name: info for info in self.settings}

	@classmethod
	def load(cls, path: str | os.PathLike[str] | None = None) -> Library:
		resolved = os.path.abspath(path or _default_library())
		if resolved not in cls._loaded:
			cls._loaded[resolved] = cls(resolved)
		return cls._loaded[resolved]

	def setting(self, name: str) -> SettingInfo:
		try:
			return self._settings_by_name[name]
		except KeyError:
			raise SettingError(f"unknown setting {name}") from None

	def voice(self, voice: int | str) -> VoiceInfo:
		for info in self.voices:
			if voice in (info.index, info.id, info.name):
				return info
		raise SettingError(f"unknown voice {voice!r}")

	def set_log(self, handler: LogHandler | None, level: LogLevel = LogLevel.INFO) -> None:
		if handler is None:
			self._check(self._dll.spm_set_log(_LogCallback(), None, int(level)))
			self._log_callback = None
			return

		def forward(user: int | None, raw_level: int, message: bytes) -> None:
			try:
				handler(LogLevel(raw_level), message.decode("utf-8", "replace"))
			except Exception:
				pass

		callback = _LogCallback(forward)
		self._check(self._dll.spm_set_log(callback, None, int(level)))
		self._log_callback = callback

	def _last_error(self) -> str:
		return self._dll.spm_last_error().decode("utf-8", "replace")

	def _check(self, rc: int) -> int:
		if rc >= 0:
			return rc
		error = SettingError if rc in (_UNKNOWN_SETTING, _OUT_OF_RANGE) else Error
		raise error(self._last_error())

	def _created(self, handle: int | None) -> int:
		if not handle:
			raise Error(self._last_error())
		return handle

	def _setting_info(self, index: int) -> SettingInfo:
		raw = _SettingInfo()
		self._check(self._dll.spm_setting_at(index, ctypes.byref(raw)))
		return SettingInfo(
			raw.name.decode("ascii"),
			raw.description.decode("utf-8"),
			SettingKind(raw.kind),
			raw.minimum,
			raw.maximum,
			raw.default_value if raw.has_default else None,
		)

	def _setting_value(self, name: str, value: int | bool | str) -> int:
		info = self.setting(name)
		if info.kind == SettingKind.VOICE and isinstance(value, str):
			value = self.voice(value).index
		if isinstance(value, str) or not isinstance(value, int):
			raise SettingError(f"setting {name} takes an integer, not {value!r}")
		return int(value)


def voices(library: Library | None = None) -> list[VoiceInfo]:
	return (library or Library.load()).voices


def setting_infos(library: Library | None = None) -> list[SettingInfo]:
	return (library or Library.load()).settings


def set_log(handler: LogHandler | None, level: LogLevel = LogLevel.INFO, library: Library | None = None) -> None:
	(library or Library.load()).set_log(handler, level)


class Settings:
	def __init__(self, library: Library | None = None, /, **values: SettingValue) -> None:
		self._library = library or Library.load()
		self._adopt(self._library._dll.spm_settings_new())
		self.update(**values)

	def _adopt(self, handle: int | None) -> None:
		self._handle = self._library._created(handle)
		self._finalizer = weakref.finalize(self, self._library._dll.spm_settings_free, self._handle)

	def __getitem__(self, name: str) -> int | None:
		value = c_int()
		rc = self._library._check(self._library._dll.spm_settings_get(self._handle, _utf8(name), ctypes.byref(value)))
		return None if rc == _UNSET else value.value

	def __setitem__(self, name: str, value: SettingValue) -> None:
		if value is None:
			self._library._check(self._library._dll.spm_settings_reset(self._handle, _utf8(name)))
			return
		chosen = self._library._setting_value(name, value)
		self._library._check(self._library._dll.spm_settings_set(self._handle, _utf8(name), chosen))

	def __delitem__(self, name: str) -> None:
		self[name] = None

	def __iter__(self) -> Iterator[str]:
		return iter(info.name for info in self._library.settings)

	def __contains__(self, name: object) -> bool:
		return any(info.name == name for info in self._library.settings)

	def __repr__(self) -> str:
		return f"Settings({', '.join(f'{k}={v!r}' for k, v in self.as_dict().items())})"

	def __eq__(self, other: object) -> bool:
		return isinstance(other, Settings) and self.as_dict() == other.as_dict()

	def update(self, **values: SettingValue) -> Settings:
		for name, value in values.items():
			self[name] = value
		return self

	def as_dict(self) -> dict[str, int | None]:
		return {name: self[name] for name in self}

	def copy(self) -> Settings:
		clone = Settings.__new__(Settings)
		clone._library = self._library
		clone._adopt(self._library._dll.spm_settings_clone(self._handle))
		return clone


class Utterance:
	def __init__(self, library: Library | None = None, /, text: str | None = None) -> None:
		self._library = library or Library.load()
		self._adopt(self._library._dll.spm_utterance_new())
		if text is not None:
			self.text(text)

	def _adopt(self, handle: int | None) -> None:
		self._handle = self._library._created(handle)
		self._finalizer = weakref.finalize(self, self._library._dll.spm_utterance_free, self._handle)

	@classmethod
	def from_ssml(cls, ssml: str, library: Library | None = None) -> Utterance:
		utterance = cls.__new__(cls)
		utterance._library = library or Library.load()
		utterance._adopt(utterance._library._dll.spm_utterance_from_ssml(_utf8(ssml)))
		return utterance

	def _add(self, rc: int) -> Utterance:
		self._library._check(rc)
		return self

	def text(self, text: str) -> Utterance:
		return self._add(self._library._dll.spm_utterance_text(self._handle, _utf8(text)))

	def mark(self, name: str) -> Utterance:
		return self._add(self._library._dll.spm_utterance_mark(self._handle, _utf8(name)))

	def spell(self, text: str) -> Utterance:
		return self._add(self._library._dll.spm_utterance_spell(self._handle, _utf8(text)))

	def pause(self, milliseconds: int) -> Utterance:
		return self._add(self._library._dll.spm_utterance_pause(self._handle, int(milliseconds)))

	def set(self, name: str, value: int | bool | str) -> Utterance:
		chosen = self._library._setting_value(name, value)
		return self._add(self._library._dll.spm_utterance_set(self._handle, _utf8(name), chosen))

	def reset(self, name: str) -> Utterance:
		return self._add(self._library._dll.spm_utterance_reset(self._handle, _utf8(name)))

	def adjust(self, name: str, percent: int) -> Utterance:
		return self._add(self._library._dll.spm_utterance_adjust(self._handle, _utf8(name), int(percent)))

	def push(self) -> Utterance:
		return self._add(self._library._dll.spm_utterance_push(self._handle))

	def pop(self) -> Utterance:
		return self._add(self._library._dll.spm_utterance_pop(self._handle))


class Dictionary:
	def __init__(self, library: Library, handle: int | None) -> None:
		self._library = library
		self._handle = library._created(handle)
		self._finalizer = weakref.finalize(self, library._dll.spm_dictionary_free, self._handle)

	@classmethod
	def parse(cls, text: str, library: Library | None = None) -> Dictionary:
		library = library or Library.load()
		return cls(library, library._dll.spm_dictionary_parse(_utf8(text)))

	@classmethod
	def load(cls, path: str | os.PathLike[str], library: Library | None = None) -> Dictionary:
		library = library or Library.load()
		return cls(library, library._dll.spm_dictionary_load(_utf8(os.fspath(path))))

	def __len__(self) -> int:
		return self._library._check(self._library._dll.spm_dictionary_size(self._handle))


class Stream:
	def __init__(self, engine: Engine, handle: int, keep: tuple[object, ...]) -> None:
		self._engine = engine
		self._handle: int | None = handle
		self._keep = keep
		self._event = _Event()
		self._outcome: bool | None = None

	def __iter__(self) -> Stream:
		return self

	def __next__(self) -> bytes | Mark:
		if not self._handle:
			raise StopIteration
		library = self._engine.library
		if library._check(library._dll.spm_stream_next(self._handle, ctypes.byref(self._event))) == 0:
			self._outcome = library._check(library._dll.spm_stream_outcome(self._handle)) == _OK
			self.close()
			raise StopIteration
		event = self._event
		if event.kind == _EVENT_AUDIO:
			return ctypes.string_at(event.samples, event.count * 2)
		return Mark(event.name.decode("utf-8", "replace"), event.sample)

	@property
	def completed(self) -> bool | None:
		return self._outcome

	def close(self) -> None:
		if self._handle:
			self._engine.library._dll.spm_stream_free(self._handle)
			self._handle = None
			self._keep = ()
		if self._engine._current() is self:
			self._engine._stream = None

	def __enter__(self) -> Stream:
		return self

	def __exit__(self, *exc: object) -> None:
		self.close()

	def __del__(self) -> None:
		self.close()


class Engine:
	def __init__(self, resources: str | os.PathLike[str] | None = None, library: Library | str | os.PathLike[str] | None = None) -> None:
		self.library = library if isinstance(library, Library) else Library.load(library)
		self._dll = self.library._dll
		self._stream: weakref.ref[Stream] | None = None
		path = None if resources is None else _utf8(os.fspath(resources))
		self._handle: int | None = self.library._created(self._dll.spm_engine_new(path))
		self._finalizer = weakref.finalize(self, self._dll.spm_engine_free, self._handle)

	def _current(self) -> Stream | None:
		return self._stream() if self._stream is not None else None

	def close(self) -> None:
		stream = self._current()
		if stream is not None:
			stream.close()
		if self._handle:
			self._finalizer()
			self._handle = None

	def __enter__(self) -> Engine:
		return self

	def __exit__(self, *exc: object) -> None:
		self.close()

	def _open(self) -> int:
		if not self._handle:
			raise Error("the engine is closed")
		return self._handle

	def _ready(self) -> int:
		handle = self._open()
		if self._current() is not None:
			raise Error("the engine is streaming; finish or close the stream first")
		return handle

	def settings(self, **values: SettingValue) -> Settings:
		return Settings(self.library, **values)

	def utterance(self, text: str | None = None) -> Utterance:
		return Utterance(self.library, text)

	def ssml(self, ssml: str) -> Utterance:
		return Utterance.from_ssml(ssml, self.library)

	def preset(self, voice: int | str) -> Preset:
		index = self.library.voice(voice).index
		speed, timbre, melody = c_int(), c_int(), c_int()
		self.library._check(self._dll.spm_engine_preset(self._open(), index, ctypes.byref(speed), ctypes.byref(timbre), ctypes.byref(melody)))
		return Preset(speed.value, timbre.value, melody.value if melody.value >= 0 else None)

	def _utterance(self, speech: str | Utterance) -> Utterance:
		return speech if isinstance(speech, Utterance) else Utterance(self.library, speech)

	def speak(
		self,
		speech: str | Utterance,
		settings: Settings | None = None,
		on_audio: AudioHandler | None = None,
		on_mark: MarkHandler | None = None,
	) -> bool:
		handle = self._ready()
		failure: list[BaseException] = []
		utterance = self._utterance(speech)

		def audio(user: int | None, samples: ctypes._Pointer[c_int16], count: int) -> int:
			if failure:
				return 1
			try:
				return 0 if on_audio is None or on_audio(ctypes.string_at(samples, count * 2)) else 1
			except BaseException as e:
				failure.append(e)
				return 1

		def mark(user: int | None, name: bytes, sample: int) -> None:
			if failure or on_mark is None:
				return
			try:
				on_mark(name.decode("utf-8", "replace"), sample)
			except BaseException as e:
				failure.append(e)

		chosen = settings._handle if settings is not None else None
		rc = self._dll.spm_engine_speak(handle, utterance._handle, chosen, _AudioCallback(audio), _MarkCallback(mark), None)
		if failure:
			raise failure[0]
		return self.library._check(rc) == _OK

	def stream(self, speech: str | Utterance, settings: Settings | None = None) -> Stream:
		handle = self._ready()
		utterance = self._utterance(speech)
		chosen = settings._handle if settings is not None else None
		stream = Stream(self, self.library._created(self._dll.spm_engine_start(handle, utterance._handle, chosen)), (utterance, settings))
		self._stream = weakref.ref(stream)
		return stream

	def render(self, speech: str | Utterance, settings: Settings | None = None, /, **values: SettingValue) -> bytes:
		chosen = (settings.copy() if settings is not None else self.settings()).update(**values)
		chunks: list[bytes] = []
		self.speak(speech, chosen, lambda data: chunks.append(data) is None)
		return b"".join(chunks)

	def stress(self, text: str) -> str:
		result = self._dll.spm_engine_stress(self._ready(), _utf8(text))
		if result is None:
			raise Error(self.library._last_error())
		return result.decode("utf-8")

	def add_dictionary(self, dictionary: Dictionary | str | os.PathLike[str]) -> None:
		if not isinstance(dictionary, Dictionary):
			dictionary = Dictionary.load(dictionary, self.library)
		if dictionary._library is not self.library:
			raise Error("the dictionary was made with another library than this engine")
		self.library._check(self._dll.spm_engine_add_dictionary(self._ready(), dictionary._handle))

	def clear_dictionaries(self) -> None:
		self.library._check(self._dll.spm_engine_clear_dictionaries(self._ready()))

	def reset_state(self) -> None:
		self.library._check(self._dll.spm_engine_reset_state(self._ready()))

	def stop(self) -> None:
		if self._handle:
			self._dll.spm_engine_stop(self._handle)
