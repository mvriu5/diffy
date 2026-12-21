import { A as e, C as t, D as n, E as r, F as i, I as a, L as o, M as s, N as c, O as l, P as u, S as d, T as f, a as p, b as m, c as h, g, h as _, i as v, j as ee, k as te, o as ne, r as re, t as ie, w as ae, x as oe, y } from "../share.js";
// src/writer/zxing_writer.js
function se(e, t) {
	(t == null || t > e.length) && (t = e.length);
	for (var n = 0, r = Array(t); n < t; n++) r[n] = e[n];
	return r;
}
function ce(e) {
	if (Array.isArray(e)) return e;
}
function le(e, t, n) {
	return t in e ? Object.defineProperty(e, t, {
		value: n,
		enumerable: !0,
		configurable: !0,
		writable: !0
	}) : e[t] = n, e;
}
function ue(e) {
	if (typeof Symbol < "u" && e[Symbol.iterator] != null || e["@@iterator"] != null) return Array.from(e);
}
function de(e, t) {
	var n = e == null ? null : typeof Symbol < "u" && e[Symbol.iterator] || e["@@iterator"];
	if (n != null) {
		var r = [], i = !0, a = !1, o, s;
		try {
			for (n = n.call(e); !(i = (o = n.next()).done) && (r.push(o.value), !(t && r.length === t)); i = !0);
		} catch (e) {
			a = !0, s = e;
		} finally {
			try {
				!i && n.return != null && n.return();
			} finally {
				if (a) throw s;
			}
		}
		return r;
	}
}
function fe() {
	throw TypeError("Invalid attempt to destructure non-iterable instance.\nIn order to be iterable, non-array objects must have a [Symbol.iterator]() method.");
}
function pe(e, t) {
	return ce(e) || de(e, t) || he(e, t) || fe();
}
function me(e) {
	return ce(e) || ue(e) || he(e) || fe();
}
function he(e, t) {
	if (e) {
		if (typeof e == "string") return se(e, t);
		var n = Object.prototype.toString.call(e).slice(8, -1);
		if (n === "Object" && e.constructor && (n = e.constructor.name), n === "Map" || n === "Set") return Array.from(e);
		if (n === "Arguments" || /^(?:Ui|I)nt(?:8|16|32)(?:Clamped)?Array$/.test(n)) return se(e, t);
	}
}
async function b() {
	let e = arguments.length > 0 && arguments[0] !== void 0 ? arguments[0] : {};
	var t, n, r = e, i = !!globalThis.window, a = !!globalThis.WorkerGlobalScope;
	(n = globalThis.process) != null && (t = n.versions) != null && t.node && globalThis.process;
	var o = "./this.program", s = (e, t) => {
		throw t;
	}, c = void 0, l = "";
	function u(e) {
		return r.locateFile ? r.locateFile(e, l) : l + e;
	}
	var d, f;
	if (i || a || typeof fetch == "function") {
		try {
			l = new URL(".", c).href;
		} catch {}
		a && (f = (e) => {
			var t = new XMLHttpRequest();
			return t.open("GET", e, !1), t.responseType = "arraybuffer", t.send(null), new Uint8Array(t.response);
		}), d = async (e) => {
			var t = await fetch(e, { credentials: "same-origin" });
			if (t.ok) return t.arrayBuffer();
			throw Error(t.status + " : " + t.url);
		};
	}
	var p = console.log.bind(console), m = console.error.bind(console), h, g = !1, _;
	class v {}
	class ee extends v {
		constructor(e) {
			super(), this.excPtr = e;
		}
	}
	function te() {
		return Q.buffer;
	}
	function ne() {
		var e;
		if (!(x != null && (e = x.buffer) != null && e.resizable)) {
			var t = te();
			x = new Int8Array(t), W = new Int16Array(t), r.HEAPU8 = M = new Uint8Array(t), K = new Uint16Array(t), G = new Int32Array(t), D = new Uint32Array(t), Ve = new Float32Array(t), He = new Float64Array(t);
		}
	}
	function re() {
		var e = r.preRun;
		e && (typeof e == "function" && (e = [e]), S.push(...e)), ge(S);
	}
	function ie() {
		$.ia();
	}
	function ae() {
		var e = r.postRun;
		e && (typeof e == "function" && (e = [e]), _e.push(...e)), ge(_e);
	}
	function oe(e) {
		var t;
		throw (t = r.onAbort) == null || t.call(r, e), e = `Aborted(${e})`, m(e), g = !0, e += ". Build with -sASSERTIONS for more info.", new WebAssembly.RuntimeError(e);
	}
	var y;
	function se() {
		return u("zxing_writer.wasm");
	}
	function ce(e) {
		if (e == y && h) return new Uint8Array(h);
		if (f) return f(e);
		throw "both async and sync fetching of the wasm failed";
	}
	async function ue(e) {
		if (!h) try {
			return await d(e);
		} catch {}
		return ce(e);
	}
	async function de(e, t) {
		try {
			var n = await ue(e);
			return await WebAssembly.instantiate(n, t);
		} catch (e) {
			m(`failed to asynchronously prepare wasm: ${e}`), oe(e);
		}
	}
	async function fe(e, t, n) {
		if (!e) try {
			var r = fetch(t, { credentials: "same-origin" });
			return await WebAssembly.instantiateStreaming(r, n);
		} catch (e) {
			m(`wasm streaming compile failed: ${e}`), m("falling back to ArrayBuffer instantiation");
		}
		return de(t, n);
	}
	function he() {
		return { a: rn };
	}
	class b {
		constructor(e) {
			le(this, "name", "ExitStatus"), this.message = `Program terminated with exit(${e})`, this.status = e;
		}
	}
	var x, ge = (e) => {
		for (; e.length > 0;) e.shift()(r);
	}, _e = [], S = [], C = !0, w = (e) => Jt(e), T = () => Xt(), ve = [], E = (e) => {
		var t = ve[e];
		return t || (ve[e] = t = tn.get(e)), t;
	}, D;
	class O {
		set_type(e) {
			D[this.ptr + 4 >> 2] = e;
		}
		get_type() {
			return D[this.ptr + 4 >> 2];
		}
		set_destructor(e) {
			D[this.ptr + 8 >> 2] = e;
		}
		get_destructor() {
			return D[this.ptr + 8 >> 2];
		}
		set_caught(e) {
			e = +!!e, x[this.ptr + 12] = e;
		}
		get_caught() {
			return x[this.ptr + 12] != 0;
		}
		set_rethrown(e) {
			e = +!!e, x[this.ptr + 13] = e;
		}
		get_rethrown() {
			return x[this.ptr + 13] != 0;
		}
		init(e, t) {
			this.set_adjusted_ptr(0), this.set_type(e), this.set_destructor(t);
		}
		set_adjusted_ptr(e) {
			D[this.ptr + 16 >> 2] = e;
		}
		get_adjusted_ptr() {
			return D[this.ptr + 16 >> 2];
		}
		constructor(e) {
			this.excPtr = e, this.ptr = e - 24;
		}
	}
	var ye = [], be = 0, k = null, A = (e) => qt(e), j = (e) => {
		var t = k == null ? void 0 : k.excPtr;
		if (!t) return A(0), 0;
		var n = new O(t);
		n.set_adjusted_ptr(t);
		var r = n.get_type();
		if (!r) return A(0), t;
		for (var i of e) {
			if (!i || i === r) break;
			var a = n.ptr + 16;
			if ($t(i, r, a)) return A(i), t;
		}
		return A(r), t;
	}, xe = (e) => {
		throw e;
	}, Se = (e) => {
		throw e;
	}, M, Ce = globalThis.TextDecoder && new TextDecoder(), we = (e, t, n, r) => {
		var i = t + n;
		if (r) return i;
		for (; e[t] && !(t >= i);) ++t;
		return t;
	}, Te = function(e) {
		let t = arguments.length > 1 && arguments[1] !== void 0 ? arguments[1] : 0, n = arguments.length > 2 ? arguments[2] : void 0, r = arguments.length > 3 ? arguments[3] : void 0;
		var i = we(e, t, n, r);
		if (i - t > 16 && e.buffer && Ce) return Ce.decode(e.subarray(t, i));
		for (var a = ""; t < i;) {
			var o = e[t++];
			if (!(o & 128)) a += String.fromCharCode(o);
			else {
				var s = e[t++] & 63;
				if ((o & 224) == 192) a += String.fromCharCode((o & 31) << 6 | s);
				else {
					var c = e[t++] & 63;
					if (o = (o & 240) == 224 ? (o & 15) << 12 | s << 6 | c : (o & 7) << 18 | s << 12 | c << 6 | e[t++] & 63, o < 65536) a += String.fromCharCode(o);
					else {
						var l = o - 65536;
						a += String.fromCharCode(55296 | l >> 10, 56320 | l & 1023);
					}
				}
			}
		}
		return a;
	}, Ee = {}, De = (e, t, n) => {
		var r = t == null && e >= 1024 && e < 245029;
		if (r) {
			var i = Ee[e];
			if (i != null) return i;
		}
		return i = e ? Te(M, e, t, n) : "", r && (Ee[e] = i), i;
	};
	function N(e) {
		return this.fromWireType(D[e >> 2]);
	}
	var Oe = (e) => {
		for (; e.length;) {
			var t = e.pop();
			e.pop()(t);
		}
	}, ke = (e) => Yt(e), P = {}, F = {}, I = {};
	class Ae extends Error {
		constructor(e) {
			super(e), this.name = "BindingError";
		}
	}
	var L = (e) => {
		throw new Ae(e);
	}, R = {};
	function je(e, t) {
		let n = arguments.length > 2 && arguments[2] !== void 0 ? arguments[2] : {};
		var r = t.name;
		if (e || L(`type "${r}" must have a positive integer typeid pointer`), I[e]) {
			if (n.ignoreDuplicateRegistrations) return;
			L(`Cannot register type '${r}' twice`);
		}
		if (I[e] = t, delete R[e], F[e]) {
			var i = F[e];
			delete F[e], i.forEach((e) => e());
		}
	}
	function z(e, t) {
		return je(e, t, arguments.length > 2 && arguments[2] !== void 0 ? arguments[2] : {});
	}
	class Me extends Error {
		constructor(e) {
			super(e), this.name = "InternalError";
		}
	}
	var Ne = (e) => {
		throw new Me(e);
	}, Pe = (e, t, n) => {
		e.forEach((e) => R[e] = t);
		function r(t) {
			var r = n(t);
			r.length !== e.length && Ne("Mismatched type converter count");
			for (var i = 0; i < e.length; ++i) z(e[i], r[i]);
		}
		var i = Array(t.length), a = [], o = 0;
		for (let e of t.entries()) {
			let t = pe(e, 2), n = t[0], u = t[1];
			if (I[u]) i[n] = I[u];
			else {
				var s, c, l;
				a.push(u), ((l = (s = F)[c = u]) == null ? s[c] = [] : l).push(() => {
					i[n] = I[u], ++o, o === a.length && r(i);
				});
			}
		}
		a.length === 0 && r(i);
	}, Fe = (e, t) => M.fill(0, e, e + t), Ie = {}, B = (e) => {
		var t = e, n = e >= 1024 && e < 245029;
		if (n) {
			var r = Ie[t];
			if (r != null) return r;
		}
		for (var i = "";;) {
			var a = M[e++];
			if (!a) break;
			i += String.fromCharCode(a);
		}
		return n && (Ie[t] = i), i;
	}, Le = [], V = [
		0,
		1,
		,
		1,
		null,
		1,
		!0,
		1,
		!1,
		1
	], H = {
		toValue: (e) => (e || L(`Cannot use deleted val. handle = ${e}`), V[e]),
		toHandle: (e) => {
			switch (e) {
				case void 0: return 2;
				case null: return 4;
				case !0: return 6;
				case !1: return 8;
				default: {
					let t = Le.pop() || V.length;
					return V[t] = e, V[t + 1] = 1, t;
				}
			}
		}
	}, Re = [], ze = (e) => {
		if (e > 9 && --V[e + 1] === 0) {
			var t = V[e];
			V[e] = void 0;
			var n = Re[e];
			n && (Re[e] = void 0, n(t)), Le.push(e);
		}
	}, Be = {
		name: "emscripten::val",
		fromWireType: (e) => {
			var t = H.toValue(e);
			return ze(e), t;
		},
		toWireType: (e, t) => H.toHandle(t),
		readValueFromPointer: N
	}, Ve, He, Ue = (e, t) => {
		switch (t) {
			case 4: return function(e) {
				return this.fromWireType(Ve[e >> 2]);
			};
			case 8: return function(e) {
				return this.fromWireType(He[e >> 3]);
			};
			default: throw TypeError(`invalid float width (${t}): ${e}`);
		}
	};
	function We(e) {
		for (var t = 1; t < e.length; ++t) if (e[t] !== null && e[t].argStackAlloc) return !0;
		return !1;
	}
	var Ge = (e, t) => Object.defineProperty(t, "name", { value: e }), Ke = {
		ftfd2: function(e, t, n, r, i, a, o, s, c) {
			return function(e, t) {
				var o = [], l = n(r, s(o, e), c(o, t));
				return i(o), a(l);
			};
		},
		ftfd3: function(e, t, n, r, i, a, o, s, c, l) {
			return function(e, t, o) {
				var u = [], d = n(r, s(u, e), c(u, t), l(u, o));
				return i(u), a(d);
			};
		},
		ftfn2: function(e, t, n, r, i, a, o, s, c) {
			return function(e, t) {
				return a(n(r, s(null, e), c(null, t)));
			};
		},
		ftfn3: function(e, t, n, r, i, a, o, s, c, l) {
			return function(e, t, i) {
				return a(n(r, s(null, e), c(null, t), l(null, i)));
			};
		},
		ftfs2: function(e, t, n, r, i, a, o, s, c, l, u) {
			return function(e, t) {
				var i = s(), o = n(r, l(null, e), u(null, t));
				return c(i), a(o);
			};
		},
		ftfs3: function(e, t, n, r, i, a, o, s, c, l, u, d) {
			return function(e, t, i) {
				var o = s(), f = n(r, l(null, e), u(null, t), d(null, i));
				return c(o), a(f);
			};
		}
	};
	function qe(e) {
		for (var t, n = 1; n < e.length; ++n) if ((t = e[n]) != null && t.usesDestructor) return !0;
		return !1;
	}
	function Je(e, t, n, r, i, a) {
		var o = t.length;
		o < 2 && L("argTypes array size mismatch! Must at least get return value and receiver (this) types!");
		var s = t[1] !== null && n !== null, c = qe(t), l = We(t), u = l && !a && !c;
		l && !u && (c = !0);
		var d = !t[0].isVoid, f = o - 2, p = t[0], m = t[1], h = [
			e,
			L,
			r,
			i,
			Oe,
			p.fromWireType.bind(p),
			m == null ? void 0 : m.toWireType.bind(m)
		];
		u && h.push(T, w);
		for (var g = 2; g < o; ++g) {
			var _ = t[g];
			h.push(_.toWireType.bind(_));
		}
		return Ge(e, (0, Ke[`${s ? "t" : "f"}${d ? "t" : "f"}${a ? "t" : "f"}${u ? "s" : c ? "d" : "n"}${f}`])(...h));
	}
	var Ye = {}, Xe = (e, t, n) => (e = e.replace(/p/g, "i"), (0, Ye[e])(t, ...n)), Ze = function(e, t) {
		let n = arguments.length > 2 && arguments[2] !== void 0 ? arguments[2] : [];
		return e.includes("j") ? Xe(e, t, n) : function(e) {
			return e;
		}(E(t)(...n));
	}, Qe = (e, t) => function() {
		return Ze(e, t, [...arguments]);
	}, U = (e, t) => {
		e = B(e);
		var n = function() {
			return e.includes("j") ? Qe(e, t) : E(t);
		}();
		return typeof n != "function" && L(`unknown function pointer with signature ${e}: ${t}`), n;
	}, $e = (e, t, n) => {
		if (e[t].overloadTable === void 0) {
			var r = e[t];
			e[t] = function() {
				var r = [...arguments];
				return e[t].overloadTable[r.length] || L(`Function '${n}' called with an invalid number of arguments (${r.length}) - expects one of (${e[t].overloadTable})!`), e[t].overloadTable[r.length].apply(this, r);
			}, e[t].overloadTable = [], e[t].overloadTable[r.argCount] = r;
		}
	}, et = (e, t) => Object.prototype.hasOwnProperty.call(e, t), tt = (e, t, n) => {
		et(r, e) ? ((n === void 0 || r[e].overloadTable !== void 0 && r[e].overloadTable[n] !== void 0) && L(`Cannot register public name '${e}' twice`), $e(r, e, e), r[e].overloadTable[n] && L(`Cannot register multiple overloads of a function with the same number of arguments (${n})!`), r[e].overloadTable[n] = t) : (r[e] = t, r[e].argCount = n);
	}, nt = (e) => {
		e = e.trim();
		let t = e.indexOf("(");
		return t === -1 ? e : e.slice(0, t);
	}, rt = (e, t) => {
		for (var n = [], r = 0; r < e; r++) n.push(D[t + r * 4 >> 2]);
		return n;
	}, it = (e, t, n) => {
		et(r, e) || Ne("Replacing nonexistent public symbol"), r[e].overloadTable !== void 0 && n !== void 0 ? r[e].overloadTable[n] = t : (r[e] = t, r[e].argCount = n);
	};
	class at extends Error {}
	var ot = (e) => {
		var t = Wt(e), n = B(t);
		return X(t), n;
	}, st = (e, t) => {
		var n = [], r = {};
		throw t.forEach(function e(t) {
			r[t] || I[t] || (R[t] ? R[t].forEach(e) : (n.push(t), r[t] = !0));
		}), new at(`${e}: ` + n.map(ot).join([", "]));
	}, W, G, K, ct = (e, t, n) => {
		switch (t) {
			case 1: return n ? (e) => x[e] : (e) => M[e];
			case 2: return n ? (e) => W[e >> 1] : (e) => K[e >> 1];
			case 4: return n ? (e) => G[e >> 2] : (e) => D[e >> 2];
			default: throw TypeError(`invalid integer width (${t}): ${e}`);
		}
	}, lt = (e) => {
		for (var t = 0, n = 0; n < e.length; ++n) {
			var r = e.codePointAt(n);
			r <= 127 ? t++ : r <= 2047 ? t += 2 : r <= 65535 ? t += 3 : (t += 4, n++);
		}
		return t;
	}, ut = (e, t, n, r) => {
		if (!(r > 0)) return 0;
		for (var i = n, a = n + r - 1, o = 0; o < e.length; ++o) {
			var s = e.codePointAt(o);
			if (s <= 127) {
				if (n >= a) break;
				t[n++] = s;
			} else if (s <= 2047) {
				if (n + 1 >= a) break;
				t[n++] = 192 | s >> 6, t[n++] = 128 | s & 63;
			} else if (s <= 65535) {
				if (n + 2 >= a) break;
				t[n++] = 224 | s >> 12, t[n++] = 128 | s >> 6 & 63, t[n++] = 128 | s & 63;
			} else {
				if (n + 3 >= a) break;
				t[n++] = 240 | s >> 18, t[n++] = 128 | s >> 12 & 63, t[n++] = 128 | s >> 6 & 63, t[n++] = 128 | s & 63, o++;
			}
		}
		return t[n] = 0, n - i;
	}, dt = (e, t, n) => ut(e, M, t, n), ft = globalThis.TextDecoder ? new TextDecoder("utf-16le") : void 0, pt = (e, t, n) => {
		var r = e >> 1, i = we(K, r, Math.floor(t / 2), n);
		if (i - r > 16 && ft) return ft.decode(K.subarray(r, i));
		for (var a = "", o = r; o < i; ++o) {
			var s = K[o];
			a += String.fromCharCode(s);
		}
		return a;
	}, mt = (e, t, n) => {
		for (var r = "", i = e >> 2, a = 0; !(a * 4 + 4 > t); a++) {
			var o = D[i + a];
			if (!o && !n) break;
			r += String.fromCodePoint(o);
		}
		return r;
	}, ht = (e) => e.length * 2, gt = (e) => {
		for (var t = 0, n = 0; n < e.length; ++n) e.codePointAt(n) > 65535 && n++, t += 4;
		return t;
	}, _t = function(e, t) {
		let n = arguments.length > 2 && arguments[2] !== void 0 ? arguments[2] : 0x7fffffff;
		if (n < 2) return 0;
		n -= 2;
		for (var r = t, i = n < e.length * 2 ? Math.floor(n / 2) : e.length, a = 0; a < i; ++a) {
			var o = e.charCodeAt(a);
			W[t >> 1] = o, t += 2;
		}
		return W[t >> 1] = 0, t - r;
	}, vt = function(e, t) {
		let n = arguments.length > 2 && arguments[2] !== void 0 ? arguments[2] : 0x7fffffff;
		if (n < 4) return 0;
		for (var r = t, i = r + n - 4, a = 0; a < e.length; ++a) {
			var o = e.codePointAt(a);
			if (o > 65535 && a++, G[t >> 2] = o, t += 4, t + 4 > i) break;
		}
		return G[t >> 2] = 0, t - r;
	}, yt = 0, bt = [], xt = (e) => {
		var t = bt.length;
		return bt.push(e), t;
	}, St = (e, t, n) => {
		var r = [], i = e(r, n);
		return r.length && (D[t >> 2] = H.toHandle(r)), i;
	}, Ct = {
		"2t1": (e, t) => (n, r, i, a) => St(e, i, new (H.toValue(n))(t(a))),
		"3t1": (e, t) => (n, r, i, a) => St(e, i, t(a))
	}, wt = (e, t) => {
		var n = I[e];
		return n === void 0 && L(`${t} has unknown type ${ot(e)}`), n;
	}, Tt = (e, t) => {
		for (var n = Array(e), r = 0; r < e; ++r) n[r] = wt(D[t + r * 4 >> 2], `parameter ${r}`);
		return n;
	}, Et = (e) => H.toValue(D[e >> 2]), Dt = {}, Ot = (e) => {
		var t = Dt[e];
		return t === void 0 ? B(e) : t;
	}, kt = (e) => {
		if (e instanceof b || e == "unwind") return _;
		s(0, e);
	}, At = () => C || yt > 0, jt = (e) => {
		if (_ = e, !At()) {
			var t;
			(t = r.onExit) == null || t.call(r, e), g = !0;
		}
		s(0, new b(e));
	}, Mt = () => {
		if (!At()) try {
			Ut(_);
		} catch (e) {
			kt(e);
		}
	}, Nt = function(e) {
		var t = [...arguments].slice(1);
		if (!g) try {
			return e(...t);
		} catch (e) {
			kt(e);
		} finally {
			Mt();
		}
	}, q = /* @__PURE__ */ new Map(), Pt = () => performance.now(), Ft = (e, t) => Math.ceil(e / t) * t, It = () => 0x80000000, Lt = (e) => {
		var t = (e - Q.buffer.byteLength + 65535) / 65536 | 0;
		try {
			return Q.grow(t), ne(), 1;
		} catch {}
	}, Rt = {}, zt = () => o, J = () => {
		if (!J.strings) {
			var e, t, n = {
				USER: "web_user",
				LOGNAME: "web_user",
				PATH: "/",
				PWD: "/",
				HOME: "/home/web_user",
				LANG: ((e = (t = globalThis.navigator) == null ? void 0 : t.language) == null ? "C" : e).replace("-", "_") + ".UTF-8",
				_: zt()
			};
			for (var r in Rt) Rt[r] === void 0 ? delete n[r] : n[r] = Rt[r];
			var i = [];
			for (var r in n) i.push(`${r}=${n[r]}`);
			J.strings = i;
		}
		return J.strings;
	}, Bt = (e, t) => t + 2097152 >>> 0 < 4194305 - !!e ? (e >>> 0) + t * 4294967296 : NaN, Vt = [
		null,
		[],
		[]
	], Ht = (e, t) => {
		var n = Vt[e];
		!t || t === 10 ? ((e === 1 ? p : m)(Te(n)), n.length = 0) : n.push(t);
	}, Ut = (e) => {
		_ = e, jt(e);
	};
	r.noExitRuntime && (C = r.noExitRuntime), r.print && (p = r.print), r.printErr && (m = r.printErr), r.wasmBinary && (h = r.wasmBinary), r.arguments && r.arguments, r.thisProgram && (o = r.thisProgram);
	var Y = r.preInit;
	if (Y) for (typeof Y == "function" && (r.preInit = Y = [Y]); Y.length > 0;) Y.shift()();
	var Wt, X, Gt, Kt, Z, qt, Jt, Yt, Xt, Zt, Qt, $t, en, Q, tn;
	function nn(e) {
		Wt = e.ja, X = r._free = e.ka, Gt = r._malloc = e.la, Kt = e.na, Z = e.oa, qt = e.pa, Jt = e.qa, Yt = e.ra, Xt = e.sa, Zt = e.ta, Qt = e.ua, $t = e.va, en = e.wa, Ye.jiji = e.xa, Q = e.ha, tn = e.ma;
	}
	var rn = {
		T: (e, t) => E(e)(t),
		s: (e) => {
			var t = new O(e);
			return t.get_caught() || (t.set_caught(!0), be--), t.set_rethrown(!1), ye.push(t), en(e);
		},
		x: () => {
			Z(0, 0);
			var e = ye.pop();
			Zt(e.excPtr), k = null;
		},
		a: () => j([]),
		j: (e) => j([e]),
		p: (e, t) => j([e, t]),
		m: (e, t, n) => {
			new O(e).init(t, n), Qt(e), e = k = new ee(e), be++, xe(e);
		},
		e: (e) => {
			e = k == null ? k = new ee(e) : k, Se(e);
		},
		F: function(e, t, n) {
			return 0;
		},
		_: function(e, t, n) {
			return 0;
		},
		Y: () => {},
		$: function(e, t, n, r) {},
		S: () => {},
		X: () => oe(""),
		I: (e) => {
			var t = P[e];
			delete P[e];
			let n = t.rawConstructor, r = t.rawDestructor, i = t.valueSize, a = t.isTrivial, o = t.fields;
			var s = o.map((e) => e.getterReturnTypeID).concat(o.map((e) => e.setterArgumentTypeID));
			Pe([e], s, (e) => {
				var s = {};
				for (var c of o.entries()) {
					let t = pe(c, 2), n = t[0], r = t[1], i = e[n], a = e[n + o.length], u = r.getter, d = r.getterContext, f = r.setter, p = r.setterContext;
					var l = !a.usesDestructor && !a.argStackAlloc ? (e, t) => f(p, e, a.toWireType(null, t)) : (e, t) => {
						var n = [];
						f(p, e, a.toWireType(n, t)), Oe(n);
					};
					s[r.fieldName] = {
						read: (e) => i.fromWireType(u(d, e)),
						write: l,
						optional: i.optional
					};
				}
				return [{
					name: t.name,
					fromWireType: (e) => {
						var t = {};
						for (var n in s) t[n] = s[n].read(e);
						return r(e), t;
					},
					toWireType: (e, t) => {
						for (var o in s) if (!(o in t) && !s[o].optional) throw TypeError(`Missing field: "${o}"`);
						var c;
						for (o in a && !e ? (c = ke(i), Fe(c, i)) : (c = n(), e && e.push(r, c)), s) s[o].write(c, t[o]);
						return c;
					},
					readValueFromPointer: N,
					usesDestructor: !a,
					argStackAlloc: a
				}];
			});
		},
		L: () => {},
		ca: (e, t, n, r) => {
			t = B(t), z(e, {
				name: t,
				fromWireType: function(e) {
					return !!e;
				},
				toWireType: function(e, t) {
					return t ? n : r;
				},
				readValueFromPointer: function(e) {
					return this.fromWireType(M[e]);
				}
			});
		},
		aa: (e) => z(e, Be),
		G: (e, t, n) => {
			t = B(t), z(e, {
				name: t,
				fromWireType: (e) => e,
				toWireType: (e, t) => t,
				readValueFromPointer: Ue(t, n)
			});
		},
		y: (e, t, n, r, i, a, o) => {
			var s = rt(t, n);
			e = B(e), e = nt(e), i = U(r, i), tt(e, function() {
				st(`Cannot call ${e} due to unbound types`, s);
			}, t - 1), Pe([], s, (n) => {
				var r = [n[0], null].concat(n.slice(1));
				return it(e, Je(e, r, null, i, a, o), t - 1), [];
			});
		},
		n: (e, t, n, r, i) => {
			t = B(t);
			let a = r === 0, o = (e) => e;
			if (a) {
				var s = 32 - 8 * n;
				o = (e) => e << s >>> s, i = o(i);
			}
			z(e, {
				name: t,
				fromWireType: o,
				toWireType: (e, t) => t,
				readValueFromPointer: ct(t, n, r !== 0)
			});
		},
		i: (e, t, n) => {
			var r = [
				Int8Array,
				Uint8Array,
				Int16Array,
				Uint16Array,
				Int32Array,
				Uint32Array,
				Float32Array,
				Float64Array,
				Uint8ClampedArray
			][t];
			function i(e) {
				var t = D[e >> 2], n = D[e + 4 >> 2];
				return new r(x.buffer, n, t);
			}
			n = B(n), z(e, {
				name: n,
				fromWireType: i,
				readValueFromPointer: i
			}, { ignoreDuplicateRegistrations: !0 });
		},
		ba: (e, t) => {
			t = B(t), z(e, {
				name: t,
				fromWireType(e) {
					var t = D[e >> 2], n = De(e + 4, t, !0);
					return X(e), n;
				},
				toWireType(e, t) {
					t instanceof ArrayBuffer && (t = new Uint8Array(t));
					var n, r = typeof t == "string";
					r || ArrayBuffer.isView(t) && t.BYTES_PER_ELEMENT == 1 || L("Cannot pass non-string to std::string"), n = r ? lt(t) : t.length;
					var i = Gt(4 + n + 1), a = i + 4;
					return D[i >> 2] = n, r ? dt(t, a, n + 1) : M.set(t, a), i;
				},
				readValueFromPointer: N
			});
		},
		w: (e, t, n) => {
			n = B(n);
			var r, i, a;
			t === 2 ? (r = pt, i = _t, a = ht) : (r = mt, i = vt, a = gt), z(e, {
				name: n,
				fromWireType: (e) => {
					var n = D[e >> 2], i = r(e + 4, n * t, !0);
					return X(e), i;
				},
				toWireType: (e, r) => {
					typeof r != "string" && L(`Cannot pass non-string to C++ string type ${n}`);
					var o = a(r), s = Gt(4 + o + t);
					return D[s >> 2] = o / t, i(r, s + 4, o + t), s;
				},
				readValueFromPointer: N
			});
		},
		v: (e, t, n, r, i, a, o, s) => {
			P[e] = {
				name: B(t),
				rawConstructor: U(n, r),
				rawDestructor: U(i, a),
				valueSize: o,
				isTrivial: !!s,
				fields: []
			};
		},
		K: (e, t, n, r, i, a, o, s, c, l) => {
			P[e].fields.push({
				fieldName: B(t),
				getterReturnTypeID: n,
				getter: U(r, i),
				getterContext: a,
				setterArgumentTypeID: o,
				setter: U(s, c),
				setterContext: l
			});
		},
		da: (e, t) => {
			t = B(t), z(e, {
				isVoid: !0,
				name: t,
				fromWireType: () => {},
				toWireType: () => {}
			});
		},
		W: () => {
			C = !1, yt = 0;
		},
		ga: (e, t, n) => {
			var r = me(Tt(e, t)), i = r[0], a = r.slice(1), o = a.map((e) => e == Be ? Et : e.readValueFromPointer.bind(e));
			e--;
			var s = (0, Ct[`${n}${i.isVoid ? "f" : "t"}${e}`])(...i.isVoid ? o : [i.toWireType.bind(i), ...o]);
			return xt(Ge(`methodCaller<(${a.map((e) => e.name)}) => ${i.name}>`, s));
		},
		V: ze,
		H: (e) => e ? (e = Ot(e), H.toHandle(globalThis[e])) : H.toHandle(globalThis),
		z: (e) => {
			e > 9 && (V[e + 1] += 1);
		},
		fa: (e, t, n, r, i) => bt[e](t, n, r, i),
		ea: (e) => {
			Oe(H.toValue(e)), ze(e);
		},
		O: (e, t) => {
			if (q.has(e) && (clearTimeout(q.get(e)), q.delete(e)), !t) return 0;
			var n = setTimeout(() => {
				q.delete(e), Nt(Kt, e, Pt());
			}, t);
			return q.set(e, n), 0;
		},
		R: (e) => {
			var t = M.length;
			e >>>= 0;
			var n = It();
			if (e > n) return !1;
			for (var r = 1; r <= 4; r *= 2) {
				var i = t * (1 + .2 / r);
				if (i = Math.min(i, e + 0x6000000), Lt(Math.min(n, Ft(Math.max(e, i), 65536)))) return !0;
			}
			return !1;
		},
		P: (e, t) => {
			var n = 0, r = 0;
			for (var i of J()) {
				var a = t + n;
				D[e + r >> 2] = a, n += dt(i, a, 1 / 0) + 1, r += 4;
			}
			return 0;
		},
		Q: (e, t) => {
			var n = J();
			D[e >> 2] = n.length;
			var r = 0;
			for (var i of n) r += lt(i) + 1;
			return D[t >> 2] = r, 0;
		},
		D: () => 52,
		Z: () => 52,
		J: function(e, t, n) {
			return Bt(t, n), 70;
		},
		E: (e, t, n, r) => {
			for (var i = 0, a = 0; a < n; a++) {
				var o = D[t >> 2], s = D[t + 4 >> 2];
				t += 8;
				for (var c = 0; c < s; c++) Ht(e, M[o + c]);
				i += s;
			}
			return D[r >> 2] = i, 0;
		},
		r: function(e, t, n, r, i, a) {
			var o = T();
			try {
				return E(e)(t, n, r, i, a);
			} catch (e) {
				if (w(o), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		f: function(e, t) {
			var n = T();
			try {
				return E(e)(t);
			} catch (e) {
				if (w(n), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		g: function(e, t, n) {
			var r = T();
			try {
				return E(e)(t, n);
			} catch (e) {
				if (w(r), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		b: function(e, t, n, r) {
			var i = T();
			try {
				return E(e)(t, n, r);
			} catch (e) {
				if (w(i), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		M: function(e, t, n, r, i) {
			var a = T();
			try {
				return E(e)(t, n, r, i);
			} catch (e) {
				if (w(a), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		A: function(e, t, n, r, i, a) {
			var o = T();
			try {
				return E(e)(t, n, r, i, a);
			} catch (e) {
				if (w(o), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		B: function(e, t, n, r, i, a, o) {
			var s = T();
			try {
				return E(e)(t, n, r, i, a, o);
			} catch (e) {
				if (w(s), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		u: function(e, t, n, r, i, a, o, s) {
			var c = T();
			try {
				return E(e)(t, n, r, i, a, o, s);
			} catch (e) {
				if (w(c), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		l: function(e) {
			var t = T();
			try {
				E(e)();
			} catch (e) {
				if (w(t), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		h: function(e, t) {
			var n = T();
			try {
				E(e)(t);
			} catch (e) {
				if (w(n), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		d: function(e, t, n) {
			var r = T();
			try {
				E(e)(t, n);
			} catch (e) {
				if (w(r), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		c: function(e, t, n, r) {
			var i = T();
			try {
				E(e)(t, n, r);
			} catch (e) {
				if (w(i), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		o: function(e, t, n, r, i) {
			var a = T();
			try {
				E(e)(t, n, r, i);
			} catch (e) {
				if (w(a), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		q: function(e, t, n, r, i, a) {
			var o = T();
			try {
				E(e)(t, n, r, i, a);
			} catch (e) {
				if (w(o), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		N: function(e, t, n, r, i, a, o) {
			var s = T();
			try {
				E(e)(t, n, r, i, a, o);
			} catch (e) {
				if (w(s), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		t: function(e, t, n, r, i, a, o, s, c) {
			var l = T();
			try {
				E(e)(t, n, r, i, a, o, s, c);
			} catch (e) {
				if (w(l), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		k: function(e, t, n, r, i, a, o, s, c, l, u) {
			var d = T();
			try {
				E(e)(t, n, r, i, a, o, s, c, l, u);
			} catch (e) {
				if (w(d), !(e instanceof v)) throw e;
				Z(1, 0);
			}
		},
		C: (e) => e,
		U: jt
	}, $ = await async function() {
		function e(e) {
			return $ = e.exports, nn($), ne(), $;
		}
		var t = he(), n = r.instantiateWasm;
		if (n) return new Promise((r) => {
			n(t, (t, n) => {
				r(e(t));
			});
		});
		y != null || (y = se());
		var i = await fe(h, y, t);
		return i.module, e(i.instance);
	}();
	return await async function() {
		var e;
		re();
		var t = r.setStatus;
		t && (t("Running..."), await new Promise((e) => setTimeout(e, 1)), setTimeout(t, 1, "")), g || (ie(), (e = r.onRuntimeInitialized) == null || e.call(r), ae());
	}(), r;
}
// src/writer/index.ts
function x(e) {
	return p(b, e);
}
function ge() {
	return ne(b);
}
function _e(e) {
	return x({
		overrides: e,
		equalityFn: Object.is,
		fireImmediately: !0
	});
}
function S(e) {
	x({
		overrides: e,
		equalityFn: Object.is,
		fireImmediately: !1
	});
}
async function C(e, t) {
	return h(b, e, t);
}
var w = "360244f0ae18bbdb285f89f76e93ae4cc9c1983c1accec73e2b2bbea59a4486c";
export { y as BARCODE_FORMATS, m as BARCODE_HRI_LABELS, oe as BARCODE_META_FORMATS, d as BARCODE_SYMBOLOGIES, _ as CHARACTER_SETS, t as CREATABLE_BARCODE_FORMATS, ae as GS1_BARCODE_FORMATS, f as INDUSTRIAL_BARCODE_FORMATS, r as LINEAR_BARCODE_FORMATS, n as MATRIX_BARCODE_FORMATS, l as READABLE_BARCODE_FORMATS, te as RETAIL_BARCODE_FORMATS, re as ZXING_CPP_COMMIT, w as ZXING_WASM_SHA256, v as ZXING_WASM_VERSION, e as barcodeFormats, g as characterSets, ie as defaultWriterOptions, ee as encodeFormat, s as encodeFormats, c as formatToLabel, u as formatToSymbology, _e as getZXingModule, i as linearBarcodeFormats, a as matrixBarcodeFormats, x as prepareZXingModule, ge as purgeZXingModule, S as setZXingModuleOverrides, o as symbologyToFormats, C as writeBarcode };
