(()=>{var Lt=`
const vec3 K = vec3(.0392), W = vec3(.9882), C = vec3(.2588, .8392, .9098), O = vec3(1., .3333, .0706);
vec3 paint(float c) { return c > 2.5 ? O : c > 1.5 ? C : c > .5 ? W : K; }`,Ot=`
float box(vec2 p, vec2 h) { vec2 d = abs(p) - h; return length(max(d, 0.)) + min(max(d.x, d.y), 0.); }
float mouth(vec2 p, float r, float s) {
  float l = length(p);
  if (s < .5) { p.y += r * .28; p.x = abs(p.x); return max(dot(p, vec2(.866, .5)) - r * .64, -p.y - r * .64); }
  if (s < 1.5) return min(abs(l - r * .85) - r * .15, max(l - r, p.x));
  if (s < 2.5) return l - r;
  return abs(l - r * .8) - r * .2;
}
float fill(float d) { return clamp(.5 - d / max(fwidth(d), 1e-5), 0., 1.); }`,$t=`
uniform vec4 uBend;
uniform vec2 uSide;
vec2 along(vec2 p) { vec2 d = p - uBend.xy; return vec2(dot(d, uSide), dot(d, vec2(-uSide.y, uSide.x))); }
float drop(vec2 p) { vec2 a = along(p); return dot(a * a, uBend.zw); }`,Ht=`
layout(location = 0) in vec4 a0; // corner sign, arc direction
layout(location = 1) in vec2 a1; // front or back, which face
vec3 slab(vec3 size, float r) { return vec3(a0.xy * (size.xy * .5 - r) + a0.zw * r, a1.x * size.z * .5); }
vec3 turn(vec3 l, float pitch, float yaw) {
  float c = cos(pitch), s = sin(pitch);
  l = vec3(l.x, l.y * c + l.z * s, l.z * c - l.y * s);
  c = cos(yaw); s = sin(yaw);
  return vec3(l.x * c + l.z * s, l.y, l.z * c - l.x * s);
}`,Nt=`#version 300 es
precision highp float;
precision highp usampler2DArray;
${Ht}${$t}
layout(location = 2) in vec2 cell;
layout(location = 3) in vec4 r;
uniform mat4 uVP;
uniform vec3 uEye, uOrder, uPic;
uniform vec4 uPupil, uBig, uMate, uPoke, uRing, uSee;
uniform float uT, uIn, uLook, uPupilOn, uCalm, uLid, uClear, uTall;
uniform usampler2DArray uPics;
out vec2 vP;
flat out vec2 vH;
flat out vec4 vId;
flat out vec4 vEye, vMood;
const float PI = 3.14159265;

float prompt(vec2 p) {
  float d = abs(p.y - 24.);
  float chevron = max((abs(p.x - 19.5 + d) - 2.) * .7071, d - 6.);
  vec2 b = abs(p - vec2(24., 28.)) - 2.;
  return min(chevron, max(b.x, b.y));
}
vec2 crowdOut(vec2 p, vec4 big) {
  vec2 v = p - big.xy;
  float l = max(length(v), .001);
  return p + v / l * big.w * exp(-l * l / (big.z * big.z));
}
void main() {
  vec2 at = cell + .5;
  uvec2 A = texelFetch(uPics, ivec3(cell, int(uPic.x)), 0).rg, B = texelFetch(uPics, ivec3(cell, int(uPic.y)), 0).rg;
  float q = clamp(uPic.z * 1.7 - at.x / 64. * .5 - r.x * .2, 0., 1.);
  q = q * q * (3. - 2. * q);
  float cA = float(A.r), cB = float(B.r);
  float dark = cA < .5 ? 1. : 0., darkB = cB < .5 ? 1. : 0.;
  if (uPupilOn > .5 && uPic.x < .5 && cA > .5 && at.y < 38.) {
    vec2 g = at.x < 32. ? uPupil.xy : uPupil.zw;
    dark = 1. - smoothstep(-.3, .3, prompt(at - g - vec2(at.x < 32. ? 0. : 26., 0.)));
    dark = max(dark, smoothstep(-.7, .7, abs(at.y - 24.) - mix(13.5, 1.1, uLid)));
  }
  float kind = q < .5 ? cA : cB;
  if (kind < .5) kind = max(cA, cB);
  float tall = mix(float(A.g), float(B.g), q) / 8. * uTall;
  float flip = mix(dark, darkB, q) * PI;

  float o = clamp(uOrder.x * 1.9 - distance(at, uOrder.yz) / 64. * .9, 0., 1.);
  o = o * o * (3. - 2. * o);

  float up = clamp(uIn * 2.2 - (64. - at.y) / 64. * .9 - r.x * .3, 0., 1.);
  up = 1. - pow(1. - up, 3.) * cos(up * 7.);
  if (cA < .5) up = 0.;

  vec2 p = mix(at + (r.zw - .5) * .34, at, o);
  p = crowdOut(crowdOut(p, uBig), uMate);
  // Whoever stands between the reader and the story ducks into the floor.
  float duck = uClear > 0. ? 1. - smoothstep(uClear - 1.2, uClear, distance(p, uEye.xz) + r.x * .5) : 0.;
  vec3 size = mix(vec3(.74 + .16 * r.x, .82 + .7 * r.y * r.y, .17), vec3(1., 1., .3 + tall), o);
  float state = r.w < .82 ? 1. : r.w < .92 ? 2. : 3.;

  vec3 toEye = uEye - vec3(p.x, .6, p.y);
  float yaw = mix((r.z - .5) * 2.3, atan(toEye.x, toEye.z), uLook) * (1. - o);
  float stand = mix(PI * 1.5, atan(toEye.y, length(toEye.xz)) * uLook, up);
  float pitch = mix(stand, PI * .5 + flip, o);

  float near = distance(p, uPoke.xy), wave = distance(p, uRing.xy) - uRing.z;
  float hop = uPoke.z * exp(-near * near / 5.) * .5 + uRing.w * exp(-wave * wave / 3.) * 1.4;
  hop += (1. - o) * uCalm * (state == 1. ? .035 * abs(sin(uT * 5. + r.x * 40.)) : 0.);
  if (cA < .5) hop *= o;

  float round = mix(.15, .1, o), lean = -atan(2. * uBend.z * along(p).x) * .8;
  vec3 l = slab(size, round);
  l.xy = vec2(l.x * cos(lean) - l.y * sin(lean), l.y * cos(lean) + l.x * sin(lean));
  vec3 w = turn(l, pitch, yaw);
  w.xz -= uSide * sin(lean) * size.y * .5 * up;
  w += vec3(p.x, abs(cos(pitch)) * size.y * .5 + abs(sin(pitch)) * size.z * .5 + hop - drop(p) - duck * 2.6, p.y);
  gl_Position = uVP * vec4(w, 1.);

  vP = a0.xy * (size.xy * .5 - round) + a0.zw * round;
  vH = size.xy * .5;
  vId = vec4(a1.y, kind, state, max(flip / PI * o, (1. - up) * (1. - o)));
  float step1 = floor(uT * 1.6 + r.y * 20.);
  vec2 g = vec2(fract(r.x * 7. + step1 * .618) * 1.7 - .85, -.8);
  if (state == 2.) g = vec2(0., .1);
  vec3 c = vec3(p.x, size.y * .5, p.y), v = uSee.xyz - c;
  vec3 right = turn(vec3(1., 0., 0.), pitch, yaw), above = turn(vec3(0., 1., 0.), pitch, yaw);
  vec2 s = vec2(dot(v, right), dot(v, above)) / (length(v) * .55 + .01);
  g = mix(g, clamp(s, -1., 1.), uSee.w * (1. - o));
  float blink = step(fract(uT * .21 + r.x * 9.), .035);
  vEye = vec4(.12 + .055 * r.y, .1 + .085 * r.x, .19 + .035 * r.z, .13 + .05 * r.w) * vec4(1., 1., size.x / .86, 1.);
  vMood = vec4(g, state == 3. ? .93 : max(blink, state == 1. ? .2 * r.z : 0.), .11 + .055 * r.z);
}`,Vt=`#version 300 es
precision highp float;
${Lt}${Ot}
in vec2 vP;
flat in vec2 vH;
flat in vec4 vId;
flat in vec4 vEye, vMood;
uniform vec3 uOrder;
out vec4 colour;
void main() {
  vec3 base = paint(vId.y);
  if (vId.x > 1.5) base = vId.w > .6 ? K : vId.y > 1.5 ? W : C;
  else if (vId.x > .5) base = K;
  else {
    float px = length(fwidth(vP));
    float eyeY = vH.y - .2 - vEye.w * .9;
    vec2 e = vec2(abs(vP.x) - vEye.z, vP.y - eyeY);
    float open = 1. - vMood.z;
    float ink = fill(box(e, vec2(vEye.x, max(vEye.y * open, .018))));
    vec2 ps = vEye.xy * .44, side = vec2(vP.x < 0. ? -vEye.z : vEye.z, eyeY);
    ink *= 1. - fill(box(vP - side - vMood.xy * (vEye.xy - ps) * .92, ps)) * step(.5, open);
    ink = max(ink, fill(mouth(vP - vec2(0., -vH.y + .13 + vMood.w), vMood.w, vId.z)));
    ink = max(ink, fill(-(box(vP, vH - .13) - .13 + .03)) * (1. - uOrder.x));
    base = mix(base, K, ink * (1. - smoothstep(.05, .125, px)));
  }
  colour = vec4(base, 1.);
}`,Yt=`#version 300 es
precision highp float;
${Ht}
uniform mat4 uVP;
uniform vec3 uAt, uSize;
uniform vec3 uTurn; // pitch, yaw, corner
out vec2 vP;
flat out float vFace;
void main() {
  vec3 l = slab(uSize, uTurn.z);
  gl_Position = uVP * vec4(uAt + turn(l, uTurn.x, uTurn.y), 1.);
  vP = l.xy;
  vFace = a1.y;
}`,Ut=`#version 300 es
precision highp float;
${Lt}${Ot}
in vec2 vP;
flat in float vFace;
uniform vec4 uTint;   // colour, the same again, side, back
uniform vec4 uEyes;   // half width, half height, distance from the middle, height
uniform vec4 uLook2;  // pupil x, pupil y, pupil size, lid
uniform vec4 uMouth;  // x, y, size, which sign (blends)
out vec4 colour;
void main() {
  if (vFace > .5) { colour = vec4(paint(vFace > 1.5 ? uTint.z : uTint.w), 1.); return; }
  vec3 base = paint(uTint.x), dark = uTint.x < .5 ? W : K;
  float open = 1. - uLook2.w;
  vec2 mid = vec2(vP.x < 0. ? -uEyes.z : uEyes.z, uEyes.w);
  float ink = fill(box(vP - mid, vec2(uEyes.x, max(uEyes.y * open, uEyes.y * .09))));
  vec2 ps = uEyes.xy * uLook2.z;
  float hold = fill(box(vP - mid - uLook2.xy * (uEyes.xy - ps) * .9, vec2(ps.x, min(ps.y, max(uEyes.y * open - uEyes.y * .1, 0.)))));
  ink *= 1. - hold * step(.12, open);
  vec2 m = vP - uMouth.xy;
  float s = floor(uMouth.w), f = uMouth.w - s;
  float d = mix(mouth(m, uMouth.z, s), mouth(m, uMouth.z, min(s + 1., 3.)), f);
  ink = max(ink, fill(d));
  colour = vec4(mix(base, dark, ink * (1. - smoothstep(.05, .125, length(fwidth(vP)) / (uEyes.x * 6.)))), 1.);
}`,Kt=`#version 300 es
precision highp float;
layout(location = 0) in vec4 a;
uniform mat4 uVP;
flat out float vSide;
${$t}
void main() { vSide = a.w; gl_Position = uVP * vec4(a.x, a.y - drop(a.xz), a.z, 1.); }`,Dt=`#version 300 es
precision highp float;
${Lt}
flat in float vSide;
uniform float uRim;
out vec4 colour;
void main() { colour = vec4(vSide > .5 ? paint(uRim) : K, 1.); }`;var le={S:[7,4,7,1,7],A:[7,5,7,5,5],L:[4,4,4,4,7],E:[7,4,6,4,7],P:[7,5,7,4,4],R:[6,5,6,5,5],I:[7,2,2,2,7],C:[7,4,4,4,7],V:[17,27,10,14,4],T:[7,2,2,2,2],O:[7,5,5,5,7]," ":[0],0:[7,5,5,5,7],1:[2,6,2,2,7],2:[7,1,7,4,7],3:[7,1,3,1,7],4:[5,5,7,1,1],6:[7,4,7,5,7],8:[7,5,7,5,7],9:[7,5,7,1,7]};function Pt(){let t=new Uint8Array(8192),e=(r,c,n,f=0)=>{t[(c*64+r)*2]=n,t[(c*64+r)*2+1]=f*8},i=(r,c,n,f,p,d)=>{for(let s=0;s<f;s++)for(let u=0;u<n;u++)e(r+u,c+s,p,d)};return{data:t,block:i,word:(r,c,n,f,p=1)=>{for(let d of r){let s=le[d],u=Math.max(1,32-Math.clz32(Math.max(...s)));s.forEach((v,b)=>{for(let g=0;g<u;g++)v>>u-1-g&1&&i(c+g*p,n+b*p,p,p,f)}),c+=u*p+Math.max(1,p-1)*(p>1?2:1)}}}}var pt=Pt();pt.block(8,12,22,24,1);pt.block(34,12,22,24,2);pt.block(8,40,48,12,1);pt.block(16,44,32,4,0);var st=Pt();st.word("SALES",8,12,1);[4,8,6,13].forEach((t,e)=>st.block(8+e*6,31,4,4,e===3?2:1,t));st.word("PRICE",35,12,2);[33,32,30,31,32,30,28,27,28,29,27,25,24,25,24,22,21,22,21,20,20,20].forEach((t,e)=>st.block(34+e,t,1,3,2,1));st.word("96",8,41,1,2);st.word("VISITORS",24,46,1);var gt=Pt();[["SALES","4 8 6 13"],["PRICE","20 TO 33"],["VISITORS","96"]].forEach(([t,e],i)=>{gt.word(t,8,11+i*15,2),gt.word(e,8,18+i*15,1)});var zt=new Uint8Array(gt.data.length);for(let t=0;t<64;t++)zt.set(gt.data.subarray(t*64*2,(t+1)*64*2),(63-t)*64*2);var Rt=[pt.data,st.data,zt],ue=t=>()=>(t=t*16807%2147483647,t/2147483647);function Wt(t){let e=ue(4711),i=[],y=[],r=[];for(let c=0;c<64;c++)for(let n=0;n<64;n++){let f=(c*64+n)*2,p=[n,c,e(),e(),e(),e()];t.some(([d,s])=>d===n&&s===c)?r.push(p):pt.data[f]?i.push(p):(st.data[f]||zt[f])&&y.push(p)}return{data:new Float32Array([...i,...y,...r].flat()),crowd:i.length,all:i.length+y.length}}var St=[36,42],Mt=[32,48],Xt=[[.0392,.0392,.0392],[.9882,.9882,.9882],[.2588,.8392,.9098],[1,.3333,.0706]];function de(t){let e=[],i=[],y=[];[[1,1],[-1,1],[-1,-1],[1,-1]].forEach(([s,u],v)=>{for(let b=0;b<=t;b++){let g=(v+b/t)*Math.PI/2;e.push([s,u,Math.cos(g),Math.sin(g)])}});let r=(s,u)=>{let v=i.length/6;for(let b of e)i.push(...b,s,u);return v},c=e.length,n=r(1,0),f=r(-1,1),p=r(1,2),d=r(-1,2);for(let s=1;s<c-1;s++)y.push(n,n+s,n+s+1,f,f+s+1,f+s);for(let s=0;s<c;s++){let u=(s+1)%c;y.push(p+s,d+s,d+u,p+s,d+u,p+u)}return{v:new Float32Array(i),index:new Uint16Array(y)}}function fe(t,e,i,y=14){let r=[],c=[],n=[[1,1],[1,-1],[-1,-1],[-1,1]].map(([s,u],v)=>Array.from({length:y+1},(b,g)=>{let h=Math.PI/2-(v+g/y)*Math.PI/2;return[64/2+s*(t-e)+Math.cos(h)*e,64/2+u*(t-e)+Math.sin(h)*e]}));n.forEach((s,u)=>{let[v,b]=s[y],[g,h]=n[(u+1)%4][0];r.push(...s);for(let l=1;l<12;l++)r.push([v+(g-v)*l/12,b+(h-b)*l/12])});let f=14,p=([s,u],v)=>[64/2+(s-64/2)*v,64/2+(u-64/2)*v],d=([s,u],v,b)=>c.push(s,v,u,b);for(let s=0;s<r.length;s++){let u=r[s],v=r[(s+1)%r.length];for(let b=0;b<f;b++){let g=p(u,b/f),h=p(v,b/f),l=p(u,(b+1)/f),a=p(v,(b+1)/f);d(g,0,0),d(l,0,0),d(a,0,0),d(g,0,0),d(a,0,0),d(h,0,0)}d(u,0,1),d(u,-i,1),d(v,-i,1),d(u,0,1),d(v,-i,1),d(v,0,1)}return new Float32Array(c)}function Ct(t){let e=(l,a)=>{let o=t.createShader(l);return t.shaderSource(o,a),t.compileShader(o),o},i=[[Nt,Vt],[Yt,Ut],[Kt,Dt]].map(([l,a])=>{let o=t.createProgram();for(let x of[e(t.VERTEX_SHADER,l),e(t.FRAGMENT_SHADER,a)])t.attachShader(o,x);return t.linkProgram(o),{p:o,at:{}}}),[y,r,c]=i,n=(l,a)=>{let o=t.createBuffer();return t.bindBuffer(l,o),t.bufferData(l,a,t.STATIC_DRAW),o},f=(l,a,o,x,w=0)=>{t.enableVertexAttribArray(l),t.vertexAttribPointer(l,a,t.FLOAT,!1,o*4,x*4),t.vertexAttribDivisor(l,w)},p=l=>{let a=de(l),o=t.createVertexArray();return t.bindVertexArray(o),n(t.ARRAY_BUFFER,a.v),f(0,4,6,0),f(1,2,6,4),n(t.ELEMENT_ARRAY_BUFFER,a.index),{vao:o,count:a.index.length}},d=Wt([St,Mt]),s=p(3);n(t.ARRAY_BUFFER,d.data),f(2,2,6,0,1),f(3,4,6,2,1);let u=p(10),v=t.createVertexArray(),b=fe(32,12,5);t.bindVertexArray(v),n(t.ARRAY_BUFFER,b),f(0,4,4,0);let g=t.createTexture();t.bindTexture(t.TEXTURE_2D_ARRAY,g),t.pixelStorei(t.UNPACK_ALIGNMENT,1),t.texStorage3D(t.TEXTURE_2D_ARRAY,1,t.RG8UI,64,64,Rt.length),Rt.forEach((l,a)=>t.texSubImage3D(t.TEXTURE_2D_ARRAY,0,0,0,a,64,64,1,t.RG_INTEGER,t.UNSIGNED_BYTE,l)),t.texParameteri(t.TEXTURE_2D_ARRAY,t.TEXTURE_MIN_FILTER,t.NEAREST),t.texParameteri(t.TEXTURE_2D_ARRAY,t.TEXTURE_MAG_FILTER,t.NEAREST),t.enable(t.DEPTH_TEST),t.enable(t.CULL_FACE);let h=(l,a)=>{var o;t.useProgram(l.p);for(let x in a){let w=a[x],A=(o=l.at)[x]??(o[x]=t.getUniformLocation(l.p,x));typeof w=="number"?t.uniform1f(A,w):w.length===16?t.uniformMatrix4fv(A,!1,w):t[`uniform${w.length}fv`](A,w)}};return{ready(){let l=t.getExtension("KHR_parallel_shader_compile");return!l||i.every(({p:a})=>t.getProgramParameter(a,l.COMPLETION_STATUS_KHR))},draw({width:l,height:a,vp:o,sky:x,wipe:w,rim:A,back:B,crowdOf:C,common:z,stars:F}){t.viewport(0,0,l,a),t.disable(t.SCISSOR_TEST),t.clearColor(...Xt[x[0]],1),t.clear(t.COLOR_BUFFER_BIT|t.DEPTH_BUFFER_BIT),w>0&&(t.enable(t.SCISSOR_TEST),t.scissor(0,a-w,l,w),t.clearColor(...Xt[x[1]],1),t.clear(t.COLOR_BUFFER_BIT),t.disable(t.SCISSOR_TEST)),t.frontFace(B?t.CW:t.CCW),A!==null&&(h(c,{uVP:o,uRim:A,uBend:z.uBend,uSide:z.uSide}),t.bindVertexArray(v),t.drawArrays(t.TRIANGLES,0,b.length/4)),C&&(h(y,{uVP:o,...z}),t.bindVertexArray(s.vao),t.drawElementsInstanced(t.TRIANGLES,s.count,t.UNSIGNED_SHORT,0,C==="crowd"?d.crowd:C==="all"?d.all:d.all+2)),t.frontFace(t.CCW),t.bindVertexArray(u.vao);for(let S of F)h(r,S),t.drawElements(t.TRIANGLES,u.count,t.UNSIGNED_SHORT,0)}}}function kt({at:t,to:e,px:i,el:y,az:r,fov:c},n,f,p,d=!1){let s=p/2/Math.tan(c/2),u=s/i,v=Math.cos(y),b=Math.sin(y),g=Math.cos(r),h=Math.sin(r),l=[g,0,-h],a=[-h*b,v,-g*b],o=[h*v,b,g*v],x=t.map((I,E)=>I+o[E]*u),w=I=>I[0]*x[0]+I[1]*x[1]+I[2]*x[2],A=Math.max(.05,u*.03),B=u*1.3+160,C=2*e[0]/n-1,z=1-2*e[1]/f,F=2*s/n,S=2*s/f,_=(B+A)/(A-B),H=2*B*A/(A-B),m=-w(l),M=-w(a),P=-w(o),L=new Float32Array([F*l[0]-C*o[0],S*a[0]-z*o[0],_*o[0],-o[0],F*l[1]-C*o[1],S*a[1]-z*o[1],_*o[1],-o[1],F*l[2]-C*o[2],S*a[2]-z*o[2],_*o[2],-o[2],F*m-C*P,S*M-z*P,_*P+H,-P]);if(d)for(let I of[1,5,9,13])L[I]*=-1;return{vp:L,eye:x,x:l,y:a,z:o,f:s,to:e,over:d,seen:I=>{let[E,T,,K]=[0,1,2,3].map(O=>L[O]*I[0]+L[O+4]*I[1]+L[O+8]*I[2]+L[O+12]);return[(E/K+1)/2*n,(1-T/K)/2*f]}}}var bt={flight:{hero:[0,.15],miss:[.179,.377],rise:[.406,.726],needs:[.794,1]},flight2:{see:[0,.3],reads:[.4,.67],safe:[.76,1]}},Gt={flight:[[0,2],[.164,0],[.391,2]],flight2:[[0,1],[.725,2]]},Zt=(t,e)=>Gt[t].reduce((i,[y,r])=>e>=y?r:i,Gt[t][0][1]),ht=(t,e=0,i=1)=>t<e?e:t>i?i:t,N=(t,e,i)=>typeof t=="number"?t+(e-t)*i:t.map((y,r)=>y+(e[r]-y)*i),pe=t=>t*t*(3-2*t),tt=(t,e,i)=>pe(ht((t-e)/(i-e))),k=Math.PI/180;function jt(t,...e){let i=0;for(;i<e.length-2&&t>=e[i+1][0];)i++;let[y,r]=e[i],[c,n]=e[i+1];return N(r,n,tt(t,y,c))}function Jt(t,e){let i=0;for(;i<e.length-2&&t>=e[i+1][0];)i++;let[y,r]=e[i],[c,n]=e[i+1],f=tt(t,y,c);return{at:N(r.at,n.at,f),to:N(r.to,n.to,f),px:r.px*(n.px/r.px)**f,el:N(r.el,n.el,f),az:N(r.az,n.az,f),fov:N(r.fov,n.fov,f)}}var $=[St[0]+.5,St[1]+.5],D=[Mt[0]+.5,Mt[1]+.5],he=(t,e=1)=>({eyes:[t*.15,t*.17,t*.225,t*.17*e],mouth:[0,-t*.235*e,t*.15]});function It(t,{at:e,w:i,h:y,d:r=.3,pitch:c,yaw:n,tint:f,f:p,tall:d,gaze:s,pupil:u=.46,lid:v=0,sign:b,corner:g=.16}){let{eyes:h,mouth:l}=he(p,d);return{uVP:t.vp,uAt:e,uSize:[i,y,r],uTurn:[c,n,Math.min(i,y)*g],uTint:f,uEyes:h,uLook2:[...s,u,v],uMouth:[...l,b]}}function Qt(t,e){let{w:i,h:y,H:r,wide:c,low:n,box:f}=e,p=Y=>[Y.x+Y.w/2,Y.y+Y.h/2],d=f.hero,s=f.miss,u={...f.rise,w:f.rise.in},v=f.needs,b=c?[4.4,5.1]:[2.7,3.2],g=c?[2.5,2.9]:[2.1,2.5],h=c?Math.min(d.w*.8,y*(n?.53:.62))/b[0]:Math.min(d.w*.6,d.h*.62)/b[0],l=c?Math.min(s.w*.56,y*.46)/g[0]:Math.min(s.w*.56,s.h*.62)/g[0],a=c?[d.x+d.w*.5,y*.59]:[d.x+d.w*.5,d.y+d.h*.5],o=c?[s.x+s.w*(n?.47:.4),y*.7]:[s.x+s.w*.42,s.y+s.h*.6],x=b[1]/2,w=Math.min(u.w,u.h*(c?.93:1))/66,[A,B]=p(v),C=200,z=Y=>{let[J,Q]=p(u);return[J+($[0]-32)*Y,Q+($[1]-32)*Y]},F=Jt(t,[[0,{at:[$[0],x,$[1]],to:a,px:h,el:(c?5:10)*k,az:-7*k,fov:26*k}],[.143,{at:[$[0],x,$[1]],to:a,px:h*1.08,el:(c?4:8)*k,az:5*k,fov:26*k}],[.214,{at:[D[0],g[1]*.55,D[1]],to:o,px:l,el:7*k,az:-23*k,fov:26*k}],[.35,{at:[D[0],g[1]*.55,D[1]],to:o,px:l*1.07,el:8*k,az:-17*k,fov:26*k}],[.429,{at:[33,0,40],to:c?[u.x+u.w*.6,y*.7]:[i*.5,u.y+u.h*.56],px:w*(c?1.12:1.4),el:40*k,az:-14*k,fov:34*k}],[.514,{at:[$[0],0,$[1]],to:z(w),px:w,el:89.9*k,az:0,fov:30*k}],[.721,{at:[$[0],0,$[1]],to:z(w*1.02),px:w*1.02,el:89.9*k,az:0,fov:30*k}],[.807,{at:[$[0],0,$[1]],to:[A,B],px:C,el:89.9*k,az:0,fov:30*k}],[1,{at:[$[0],0,$[1]],to:[A,B],px:C,el:89.9*k,az:0,fov:30*k}]]),S=kt(F,i,r,y),_=tt(t,.4,.514),H=tt(t,.726,.8),m=e.awake,M=[S.x[0],S.x[2]],P=1-tt(t,.357,.457),L=N($,D,tt(t,.143,.214)),R=[...L,...N(n?[.14,.008]:c?[.056,.008]:[.014,.001],n?[.19,.002]:c?[.07,.002]:[.016,.001],tt(t,.143,.214)).map(Y=>Y*P)],I=([Y,J])=>{let Q=Y-L[0],ft=J-L[1],xt=Q*M[0]+ft*M[1],_t=-Q*M[1]+ft*M[0];return xt*xt*R[2]+_t*_t*R[3]},E=2*Math.max(A,i-A)*1.4/C,T=2*Math.max(B,r-B)*1.4/C,K=[3.2,3.2],O=[1,1],V=jt(t,[.143,0],[.214,1]),W=N(N(b,g.map(Y=>Y*1.12),V),K,_),X=[W[0]*(E/W[0])**H,W[1]*(T/W[1])**H],U=e.hop*(1-_)*(.05+.26*V),ot=Math.atan2(S.eye[0]-$[0],S.eye[2]-$[1]),nt=Math.atan2(S.eye[1]-1.5,Math.hypot(S.eye[0]-$[0],S.eye[2]-$[1])),it=Math.min(v.w*.96,v.h*(c?.86:.8),Math.min(v.w*(n?1.13:1.25),v.h*1.2)*(1-150/y))/C,G=ht(v.h/v.w,1,c?1.05:1.3),Z=N(W[0],it,H),ct=t<.714?e.eye(S,[$[0],2,$[1]]):e.eye(null,[A,B-it*C*.15]),yt=N(nt*.8,90*k,_),ut=It(S,{at:[$[0],Math.cos(yt)*X[1]/2+Math.sin(yt)*.15+U+_*.5+H*.6-I($),$[1]],w:X[0],h:X[1],pitch:yt,yaw:ot*(1-_),tint:[3,3,0,0],f:Z,tall:N(1,G,H),gaze:ct,pupil:N(.46,.42,H),lid:e.blink,sign:0,corner:N(.17,0,H)}),lt=N(nt*.8,90*k,_),dt=N(N([1.2,1.4],g,V),O,_),vt=Math.atan2(S.eye[0]-D[0],S.eye[2]-D[1]),q=It(S,{at:[D[0],Math.cos(lt)*dt[1]/2+Math.sin(lt)*.15+(1-_)*e.bob-I(D),D[1]],w:dt[0],h:dt[1],pitch:lt,yaw:vt*(1-_),tint:[1,1,2,0],f:dt[0]*.98,gaze:[Math.sin(t*112)*.7,-.8],lid:.22,sign:1}),rt=t<.55?[0,0]:t<.6?[3,-5]:t<.657?[2,5]:[0,0],j=e.big(rt);return{look:S,sky:e.sky,wipe:e.wipe,rim:H<1?1:null,crowdOf:H<1?_>0?"all":"crowd":null,common:{uEye:S.eye,uOrder:[_,32,38],uPic:[0,0,0],uTall:1,uPupil:[...j,...j],uPupilOn:1,uLid:e.bigLid,uBig:[$[0],$[1],N(b[0],.5,_),N(b[0]*.6,0,_)*(1-H)+H*3],uMate:[D[0],D[1],1+V*1.4,(1-_)*(.4+V*1.1)],uSee:[...S.eye,tt(t,.357,.407)],uLook:N(.78,1,tt(t,.357,.429)),uT:e.t,uIn:e.enter,uCalm:m,uPoke:e.poke(S),uRing:e.ring(S),uBend:R,uSide:M,uClear:jt(t,[0,0],[.143,S.f/F.px-3.6],[.214,S.f/F.px+.7],[.35,S.f/F.px+.7],[.414,0])},stars:H<1?[ut,q]:[ut]}}var me=5;function te(t,e){let{w:i,h:y,H:r,box:c,wide:n,low:f}=e,[p,d,s]=[c.see,c.reads,c.safe].map(z=>({...z,w:z.in})),u=(z,F,S=1,_=n?.92:.9)=>Math.min(z.w*(n?1:1.02),z.h*_)/64/(Math.cos(F*k)+Math.abs(Math.sin(F*k)))*S,v=[32,-me/2,32],b=24*k,g=(z,F=.5)=>[z.x+z.w/2,z.y+z.h*F],h=n?.58:.6,l=Jt(t,[[0,{at:v,to:g(p,h),px:u(p,12,n?1:.86),el:62*k,az:12*k,fov:b}],[.27,{at:v,to:g(p,h),px:u(p,12,n?1.05:.9),el:58*k,az:7*k,fov:b}],[.42,{at:v,to:g(d,n?.625:h),px:u(d,8,n?.91:.9),el:-60*k,az:-7*k,fov:b}],[.65,{at:v,to:g(d,n?.625:h),px:u(d,8,.94),el:-64*k,az:-11*k,fov:b}],[.8,{at:v,to:g(s),px:u(s,9,1,f?1:1.1),el:72*k,az:-9*k,fov:b}],[1,{at:v,to:g(s),px:u(s,9,1.05,f?1:1.1),el:74*k,az:7*k,fov:b}]]);l.az+=e.point[0]*e.hand*5*k,l.el-=e.point[1]*e.hand*4*k;let a=l.el<0,o=ht(Math.abs(l.el),.001,89.9*k),x=kt({...l,el:o,to:a?[l.to[0],y-l.to[1]]:l.to},i,r,y,a),w=a?[2,2,0]:t<.5?[0,1,ht((t+.02)/.1)]:[0,0,0],A=e.big([0,0]),B=1-tt(t,.665,.72),C=[];if(B>0){let z=tt(t,.36,.44),F=27*l.px,S=30*Math.sin(o)*l.px,_=ht((t-.42)/.22)*4%1,H=l.to[0]+F*.15,m=l.to[1]-S-F*N(.12,.3,z),M=N(m,y+F,1-B),P=x.f/l.px*1.24,L=P/x.f,R=kt({...l,el:0,az:0,at:[0,0,0]},i,r,y),I=[0,1,2].map(E=>R.eye[E]-R.z[E]*P+R.x[E]*(H-l.to[0])*L-R.y[E]*(M-l.to[1])*L);C.push(It(R,{at:I,w:F*L,h:F*1.12*L,d:F*.1*L,pitch:.12,yaw:-.12,tint:[2,2,0,0],f:F*.96*L,gaze:N(N([0,-.9],[-.9+_*1.8,-.75],z),e.eye(null,[H,M]),e.hand*.6),sign:1,lid:e.blink}))}return{look:x,sky:e.sky,wipe:e.wipe,rim:e.rim,back:a,crowdOf:"full",common:{uEye:x.eye,uOrder:[1,32,32],uPic:w,uTall:ht((o/k-12)/24),uPupil:[...A,...A],uPupilOn:1,uLid:e.bigLid,uBig:[$[0],$[1],1,0],uMate:[D[0],D[1],1,0],uSee:[...x.eye,0],uLook:1,uT:e.t,uIn:1,uCalm:0,uPoke:e.poke(x),uRing:e.ring(x),uBend:[32,32,0,0],uSide:[1,0],uClear:0},stars:C}}function ee(){let t=document.documentElement,e=document.querySelector(".bar"),i=e.querySelector(".more"),y=i.querySelector("span"),r=e.querySelector(".places"),c=[...e.querySelectorAll('a[href^="#"]:not(.name)')],n=a=>document.getElementById(a),f=n("star"),p=document.createElement("a");p.className="here",p.innerHTML="<i></i><span></span>",e.querySelector(".get").before(p);let d="",s;function u(a){if(a===d)return;d=a,clearTimeout(s),p.removeAttribute("aria-current");let o=[...r.querySelectorAll('a[href^="#"]:not(.get)')].find(x=>x.hash===a);o&&(s=setTimeout(()=>{p.href=a,p.querySelector("span").textContent=o.textContent,p.setAttribute("aria-current","true")},160))}let v=0;function b(){v=0;let a=innerHeight*qt,o=w=>w.getBoundingClientRect().top<=a,x=o(f)?"":c.map(w=>w.hash).filter(w=>o(n(w.slice(1)))).pop();for(let w of c)w.hash===x?w.setAttribute("aria-current","true"):w.removeAttribute("aria-current");u(x??""),t.classList.toggle("past",scrollY>innerHeight*.3)}let g=()=>{v||(v=requestAnimationFrame(b))};addEventListener("scroll",g,{passive:!0}),new ResizeObserver(g).observe(document.body);function h(a,o=!0){if(a!==t.classList.contains("open")){t.classList.toggle("open",a),i.setAttribute("aria-expanded",a),y.textContent=a?"Close":"Menu";for(let x of document.querySelectorAll("main, footer"))x.inert=a;a?r.querySelector("a").focus({preventScroll:!0}):o&&i.focus({preventScroll:!0})}}i.addEventListener("click",()=>h(!t.classList.contains("open"))),addEventListener("keydown",a=>{if(!t.classList.contains("open")||(a.key==="Escape"&&h(!1),a.key!=="Tab"))return;let o=[...e.querySelectorAll("a, button")].filter(w=>w.checkVisibility({visibilityProperty:!0})),x=a.shiftKey?o[0]:o.at(-1);a.target===x&&(a.preventDefault(),o.at(a.shiftKey?-1:0).focus())}),e.addEventListener("click",a=>{let o=a.target.closest('a[href^="#"]');!o||a.metaKey||a.ctrlKey||a.shiftKey||a.altKey||(h(!1,!1),setTimeout(()=>document.querySelector(o.hash==="#safety"?"#p-safe .big":`${o.hash} .big`).focus({preventScroll:!0})))}),addEventListener("popstate",()=>h(!1));let l=t.clientWidth;addEventListener("resize",()=>{t.clientWidth!==l&&(l=t.clientWidth,h(!1,!1))});for(let a of["pagehide","pageshow"])addEventListener(a,()=>h(!1,!1));b()}var qt=.4;var wt=(t,e=0,i=1)=>t<e?e:t>i?i:t,ye=.32,ve=["#0a0a0a","#fcfcfc","#42d6e8","#ff5512"];function oe({canvas:t,gl:e}){let i=E=>document.getElementById(E),y=Ct(e),r=[["flight",Qt],["flight2",te]].map(([E,T])=>{let K=i(E),O=K.querySelector(".stage");for(let[V,[W,X]]of Object.entries(bt[E])){let U=O.querySelector(`[data-pic="${V}"] .say`);U.dataset.scCue=`${W} ${X} 0 0`,U.dataset.scRise="0"}return{id:E,el:K,stage:O,score:T,box:{},pos:0}}),c=[...document.querySelectorAll("main > section:not(.flight), .foot")].reduce((E,T)=>E+T.offsetHeight,0)/innerHeight,n=Math.max(6.3,Math.min(8.6,15.6-c));r.forEach((E,T)=>{E.el.dataset.scSpan=(n*[.49,.51][T]).toFixed(2)});let f=ScrollCraft.mount(document.body);t.className="world",t.setAttribute("aria-hidden","true"),t.style.visibility="hidden",r[0].stage.prepend(t);let p=i("safety");r[1].el.append(p);let d=Math.min(devicePixelRatio||1,2),s=0,u=0,v=0,b=!1,g=!1,h=r[0],l=0,a=0,o=0,x=0,w=-9,A=0,B=[0,0],C=[0,0],z=0,F=-9,S={at:-9,x:0,y:0},_=-9,H=[0,0],m={};function M(){s=t.clientWidth,v=t.clientHeight;let E=getComputedStyle(document.documentElement),T=document.querySelector(".bar").offsetHeight+6;[b,g]=["--beside","--low"].map(U=>E.getPropertyValue(U).trim()==="1"),t.width=Math.round(s*d),t.height=Math.round(v*d);for(let U of r){u=U.stage.offsetHeight;let ot=U.stage.getBoundingClientRect(),nt=U.el.getBoundingClientRect();U.top=nt.top+scrollY,U.travel=nt.height-u;for(let it in bt[U.id]){let G=U.stage.querySelector(`[data-pic="${it}"] .say`).getBoundingClientRect(),Z=b?G.right-ot.left+s*.015:0,ct=b?T:G.bottom-ot.top+10;U.box[it]={x:Z,y:ct,w:s-Z,h:u-ct,in:s-Z-(b?G.left-ot.left:0)}}}let{top:K,travel:O}=r[1],[V,W]=bt.flight2.safe,X=innerHeight*qt;p.style.top=`${O*V+X}px`,p.style.scrollMarginTop=`${X-O*(W-V)/2}px`,x&&!e.isContextLost()&&(cancelAnimationFrame(l),L(a*1e3)),R()}function P(E,T,K){let O=m[E]??(m[E]={from:T,to:T,at:-9});O.to!==T&&(O.from=O.to,O.to=T,O.at=K);let V=wt((K-O.at)/ye);return{pair:[O.from,O.to],k:V<1?V*V*(3-2*V):1,busy:V<1}}function L(E){l=0;let T=E/1e3,K=Math.min(.05,T-a);if(a=T,!y.ready())return R();x||(x=T,w=T),A=K>.024?A+1:Math.max(0,A-1),A>24&&d>1&&(d=Math.max(1,d*.75),A=0,t.width=Math.round(s*d),t.height=Math.round(v*d));let O=scrollY,V=r.find(q=>O<q.top+q.travel+u&&O+v>q.top);if(!V)return;h!==V&&(h=V,h.stage.prepend(t),h.pos=wt((O-h.top)/h.travel));let W=wt((O-h.top)/h.travel),X=W-h.pos;h.pos=Math.abs(X)*h.travel>u*1.3||Math.abs(X)<1e-5?W:h.pos+X*(1-Math.exp(-K*11));let U=wt((w+4.2-T)/1.4);o+=K*U;let ot=T-F<1.6?1:0;z+=(ot-z)*(1-Math.exp(-K*6)),Math.abs(ot-z)<.004&&(z=ot);for(let q of[0,1])C[q]+=(B[q]-C[q])*(1-Math.exp(-K*14));let nt=h.pos,it=f.acts.find(q=>q.el===h.el).p,G=P("sky-"+h.id,Zt(h.id,it),T),Z=[(C[0]+1)/2*s,(1-C[1])/2*u],ct=q=>{let rt=Z[0]-q.to[0],j=(q.over?u-Z[1]:Z[1])-q.to[1],Y=[0,1,2].map(Q=>q.x[Q]*rt-q.y[Q]*j-q.z[Q]*q.f),J=(.4-q.eye[1])/Y[1];return J>0&&J<50?[q.eye[0]+Y[0]*J,q.eye[2]+Y[2]*J]:[-99,-99]},yt=wt((T-x)/1.5),ut=T-S.at,lt=(T-_)/.5,dt={w:s,h:u,H:v,wide:b,low:g,box:h.box,t:o,awake:U,enter:yt,hand:z,point:C,sky:G.pair,wipe:Math.round(G.k*t.height)*(G.busy?1:0)||(G.busy?0:t.height),rim:G.pair[1]===1?2:1,blink:U>.3&&o%3.4>3.28?1:0,hop:Math.abs(Math.sin(o*5.2))*U,bob:Math.abs(Math.sin(o*9))*.03*U,bigLid:lt>0&&lt<1?Math.min(1,Math.sin(lt*Math.PI)*1.6):0,eye(q,rt){let[j,Y]=q?q.seen(rt):rt,J=Z[0]-j,Q=Y-Z[1],ft=Math.hypot(J,Q)||1,xt=Math.min(1,ft/140)*z;return[J/ft*xt,Q/ft*xt]},big(q){let rt=[q[0]+(C[0]*3-q[0])*z,q[1]+(-C[1]*5-q[1])*z];for(let j of[0,1]){let Y=Math.round(rt[j]);H[j]+=(Y-H[j])*(1-Math.exp(-K*9)),Math.abs(Y-H[j])<.02&&(H[j]=Y)}return H},poke:q=>[...ct(q),z,0],ring:q=>ut<1.6?[S.x,S.y,ut*16,Math.exp(-ut*2.6)]:[-99,-99,0,0]};h.blinkAt!==void 0&&(nt-h.blinkAt)*(h.was-h.blinkAt)<0&&(_=T),h.was=nt;let vt=h.score(nt,dt);S.fresh&&([S.x,S.y]=ct(vt.look),S.fresh=!1),y.draw({width:t.width,height:t.height,vp:vt.look.vp,...vt}),t.style.visibility="",(U>0||h.pos!==W||G.busy)&&R(!1)}function R(E=!0){E&&(w=performance.now()/1e3),l||(E&&performance.now()/1e3-a>.1&&(a=performance.now()/1e3),l=requestAnimationFrame(L))}let I=(E,T)=>{B=[E/s*2-1,1-T/u*2],F=performance.now()/1e3,R()};r[0].blinkAt=.664,r[1].blinkAt=.84;for(let E of r)E.stage.addEventListener("focusin",T=>{let[K,O]=bt[E.id][T.target.closest(".part").dataset.pic],V=(scrollY-E.top)/E.travel;(V<K||V>O)&&requestAnimationFrame(()=>scrollTo(0,E.top+E.travel*(K+O)/2))});addEventListener("scroll",()=>R(),{passive:!0}),addEventListener("scroll",()=>document.documentElement.classList.add("moved"),{passive:!0,once:!0}),addEventListener("pointermove",E=>E.pointerType==="mouse"&&I(E.clientX,E.clientY),{passive:!0});for(let E of["touchstart","touchmove"])addEventListener(E,T=>I(T.touches[0].clientX,T.touches[0].clientY),{passive:!0});t.addEventListener("click",E=>{I(E.clientX,E.clientY),C=[...B],S={at:performance.now()/1e3,fresh:!0,x:-99,y:-99},_=S.at}),t.addEventListener("webglcontextlost",E=>{E.preventDefault(),cancelAnimationFrame(l),l=1,t.style.visibility="hidden",h.stage.style.background=ve[m["sky-"+h.id]?.to??2]}),t.addEventListener("webglcontextrestored",()=>{y=Ct(e),l=0,R()}),document.addEventListener("visibilitychange",()=>document.hidden||R()),new ResizeObserver(M).observe(t),document.fonts.ready.then(M)}var Bt='<svg class="look" viewBox="6 9 7 6" aria-hidden="true"><path d="M6,9H8L11,12 8,15H6L9,12Z M11,13H13V15H11Z"/></svg>';function ne(){let t=0,e=0,i=0,y=()=>{i=0;let c=[...document.querySelectorAll(".look, .bar i, .first i")].map(n=>[n,n.parentElement.getBoundingClientRect()]).filter(([,n])=>n.bottom>0&&n.top<innerHeight);for(let[n,f]of c){let p=t-f.x-f.width/2,d=e-f.y-f.height/2,s=Math.max(140,Math.hypot(p,d));n.style.setProperty("--x",(p/s).toFixed(2)),n.style.setProperty("--y",(d/s).toFixed(2))}},r=(c,n)=>{t=c,e=n,i||(i=requestAnimationFrame(y))};for(let c of["pointermove","pointerdown"])addEventListener(c,n=>r(n.clientX,n.clientY),{passive:!0});addEventListener("focusin",c=>{let n=c.target.getBoundingClientRect();r(n.x+n.width/2,n.y+n.height/2)})}var xe="sales";function ae(t,e){let i=t.querySelector(".map"),y=[...i.querySelectorAll("[data-id]")],r=document.createElement("div");r.className="face",r.innerHTML=`<div class="eyes" role="group" aria-label="The two sides of this board">
    <button class="eye" type="button" data-side="you">${Bt}<span>You see</span></button><button class="eye" type="button" data-side="ai">${Bt}<span>Your AI reads</span></button></div>
  <div class="mouth"><div class="lip"><h3 tabindex="-1"></h3><p></p></div><div class="slab"><div class="front" role="img"></div><div class="back"></div></div><button class="lip all" type="button"><span>All 36 boards</span></button></div>
  <p class="heard" role="status"></p>`,i.after(r);let c=m=>r.querySelector(m),n=c(".front"),f=c(".back"),p=c(".slab"),d=[...r.querySelectorAll(".eye")],[s,u]=r.querySelectorAll(".lip"),v=c("h3"),b=c(".lip p"),g=m=>getComputedStyle(r).getPropertyValue(m).trim(),h={},l=m=>h[m]??(h[m]=fetch(`boards/${m}.json`).then(M=>M.ok?M.json():Promise.reject(new Error(M.status))).catch(M=>{throw delete h[m],M})),a=y.find(m=>m.dataset.id===xe),o,x=0;function w(m,M=0){for(let P of[n,f])P.querySelectorAll(".r").forEach((L,R)=>L.style.setProperty("--d",Math.abs(R-M)));p.classList.remove("hand"),x=performance.now()+1e3,r.dataset.side=m;for(let P of d)P.setAttribute("aria-pressed",P.dataset.side===m)}function A(){let[m,M]=[".pick","dd"].map(P=>a.querySelector(P).textContent);v.textContent=m,b.textContent=M,n.setAttribute("aria-label",`${m}, as a picture. ${M}`)}async function B(){let m=g("--size"),M=a.dataset.id,[P,L]=(await l(m))[M];if(a.dataset.id!==M)return;A();let R=T=>`<span class="r">${T||" "}</span>`,I=Math.max(g("--rows"),P.length,L.flat().length),E=T=>R("").repeat(I-T);n.innerHTML=P.map(R).join("")+E(P.length),f.innerHTML=L.map(T=>`<p>${T.map(R).join("")}</p>`).join("")+`<p aria-hidden="true">${E(L.flat().length)}</p>`,o=M+m}function C(m){let M=p.offsetHeight/2,P=[{clipPath:"inset(50% 0)"},{transform:`translateY(${M}px)`},{transform:`translateY(${-M}px)`}],L=[{clipPath:"inset(0)"},{transform:"none"},{transform:"none"}];return Promise.all([p,s,u].map((R,I)=>R.animate(m?[P[I],L[I]]:[L[I],P[I]],m?{duration:300,easing:"cubic-bezier(.3, 1.35, .5, 1)"}:{duration:130,easing:"ease-in",fill:"forwards"}).finished.catch(()=>{})))}async function z(m,M){a=m,i.querySelector("[aria-current]")?.removeAttribute("aria-current"),m.querySelector(".pick").setAttribute("aria-current","true");let P=M&&!e.matches;try{if(await Promise.all([l(g("--size")),P&&C(!1)]),a!==m)return;await B(),w("you"),M&&(c(".heard").textContent=`${v.textContent}. ${b.textContent}`)}catch{A(),n.innerHTML=f.innerHTML="",o=0,b.textContent=c(".heard").textContent="This one did not load. Press its name again."}finally{for(let L of[p,s,u])for(let R of L.getAnimations())R.cancel()}P&&C(!0)}let F=()=>e.matches?"auto":"smooth";y.forEach((m,M)=>{let P=m.querySelector("dt"),L=m.querySelector("dd"),R=document.createElement("button");R.type="button",R.className="pick",R.textContent=P.textContent,L.id=`line-${M}`,R.setAttribute("aria-describedby",L.id),L.hidden=!0,P.replaceChildren(R),R.addEventListener("click",()=>{m===a&&o?w(S()):z(m,!0);let{top:I,bottom:E}=r.getBoundingClientRect();I>i.getBoundingClientRect().bottom-1&&v.focus({preventScroll:!0}),(I<0||E>innerHeight)&&r.scrollIntoView({behavior:F()})})}),i.addEventListener("keydown",m=>{let M=y.findIndex(I=>I.contains(m.target)),P={ArrowDown:1,ArrowUp:-1}[m.key],L=y.length;if(M<0||m.ctrlKey||m.metaKey||m.altKey||!(P||/^\S$/.test(m.key)))return;let R=P?y[(M+P+L)%L]:[...y,...y].slice(M+1).find(I=>I.textContent.toLowerCase().startsWith(m.key.toLowerCase()));R&&(m.preventDefault(),R.querySelector(".pick").focus())});for(let m of d)m.addEventListener("click",()=>w(m.dataset.side));let S=()=>r.dataset.side==="you"?"ai":"you",_=m=>(m.clientY-n.getBoundingClientRect().top)/n.offsetHeight*n.childElementCount;p.addEventListener("click",m=>w(S(),Math.floor(_(m))));let H=m=>{if(!(performance.now()<x)){p.classList.add("hand");for(let M of[n,f])M.querySelectorAll(".r").forEach((P,L)=>P.style.setProperty("--lean",Math.max(0,1-Math.abs(L+.5-m)/3).toFixed(2)))}};p.addEventListener("pointermove",m=>m.pointerType==="mouse"&&!e.matches&&H(_(m))),p.addEventListener("pointerleave",()=>H(-9)),c(".all").addEventListener("click",()=>{a.querySelector(".pick").focus({preventScroll:!0}),i.scrollIntoView({behavior:F()})}),A(),w("you"),new IntersectionObserver((m,M)=>{m.some(P=>P.isIntersecting)&&(M.disconnect(),i.querySelector("[aria-current]")||z(a))},{rootMargin:"1200px"}).observe(t),new ResizeObserver(()=>{o&&!o.endsWith(g("--size"))&&(o=0,B().then(()=>w(r.dataset.side)))}).observe(r)}function re(t,e){let i=o=>matchMedia("(hover: none)").matches&&new IntersectionObserver(([x])=>o(x.isIntersecting),{threshold:.98}).observe(t.querySelector(".lips"));if(e.matches)return i(o=>t.classList.toggle("near",o));let y=getComputedStyle(t),[r,c]=["--square","--star"].map(o=>y.getPropertyValue(o).trim()),n=[...t.querySelectorAll("i")].flatMap((o,x)=>{let w=x?8:-8,A=[{clipPath:r,transform:"none"},{clipPath:c,transform:`translateY(-3%) scale(1.04) rotate(${w}deg)`},{clipPath:c,transform:`translateY(-7%) scale(1.3) rotate(${w*2.4}deg)`}],B=[o.animate(A,{duration:2e3,fill:"both"}),o.firstElementChild.animate({scale:[1,.62,.5]},{duration:2e3,fill:"both"})];for(let C of B)C.pause();return B}),f=0,p=0,d=0,s=0,u=0,v=!1,b=0;function g(o){let x=Math.min(.032,(o-s)/1e3);s=o,p+=((d-f)*320-p*15)*x,f+=p*x,Math.abs(d-f)<.002&&Math.abs(p)<.02&&(f=d,p=0);for(let w of n)w.currentTime=Math.max(0,Math.min(1.9,f))*1e3;u=f===d&&!p?0:requestAnimationFrame(g)}function h(){let o=v?1:b;o===1&&d<1&&l(),d=o,u||(s=performance.now(),u=requestAnimationFrame(g))}function l(){let o=t.getBoundingClientRect();for(let x=0;x<34;x++){let w=document.createElement("b"),A=Math.random()*Math.PI*2,B=o.width*(.35+Math.random()*.75),C=14+Math.random()**2*o.width*.13;w.style.cssText=`left:${x%2?75:25}%;width:${C}px;background:var(${x%3?"--w":"--c"})`,t.prepend(w),w.animate([{transform:"scale(.2)"},{transform:`translate(${Math.cos(A)*B}px, ${Math.sin(A)*B*.8-B*.25}px) rotate(${A*120}deg)`,offset:.7},{transform:`translate(${Math.cos(A)*B*1.08}px, ${Math.sin(A)*B*.8+B*.1}px) rotate(${A*160}deg) scale(0)`}],{duration:800+Math.random()*700,easing:"cubic-bezier(.1, .7, .3, 1)"}).finished.then(()=>w.remove(),()=>w.remove())}}let a=o=>{v=o,h()};t.addEventListener("pointerenter",o=>o.pointerType==="mouse"&&a(!0)),t.addEventListener("pointerleave",o=>o.pointerType==="mouse"&&a(t.matches(":focus-visible"))),t.addEventListener("pointerdown",l),t.addEventListener("focus",()=>t.matches(":focus-visible")&&a(!0)),t.addEventListener("blur",()=>a(!1)),addEventListener("pointermove",o=>{if(o.pointerType!=="mouse"||v)return;let x=t.getBoundingClientRect(),w=Math.hypot(Math.max(x.left-o.clientX,0,o.clientX-x.right),Math.max(x.top-o.clientY,0,o.clientY-x.bottom)),A=Math.max(0,.5*(1-w/360));A!==b&&(b=A,h())},{passive:!0}),i(o=>{b=+o,h()})}var mt=matchMedia("(prefers-reduced-motion: reduce)"),Et=document.getElementById("get"),Tt=Et.querySelector("code"),be=Et.querySelector(".after"),at=document.createElement("button");at.className="copy";at.type="button";at.textContent="Copy";Tt.querySelectorAll("span").forEach((t,e)=>t.style.setProperty("--i",e));var se;at.addEventListener("click",async()=>{let t=!0;try{await navigator.clipboard.writeText(Tt.textContent)}catch{getSelection().selectAllChildren(Tt),t=document.execCommand("copy")}at.textContent=t?"Copied":"Not copied",at.dataset.done=t?"yes":"no",be.textContent=t?"Now paste it into Claude Code or Codex.":"The line is selected, so you can copy it yourself.",t&&!mt.matches&&(Et.classList.remove("fed"),Et.offsetWidth,Et.classList.add("fed")),clearTimeout(se),se=setTimeout(()=>{at.textContent="Copy",at.removeAttribute("data-done")},2600)});Tt.after(at);var At=document.querySelector(".sw");At&&(At.querySelector("a").addEventListener("click",t=>{t.metaKey||t.ctrlKey||t.shiftKey||t.altKey||At.classList.add("go")}),addEventListener("pageshow",()=>At.classList.remove("go")));var ie=document.querySelector(".send");navigator.share&&ie.addEventListener("click",t=>{t.preventDefault(),navigator.share({title:document.title,url:new URL(ie.href).searchParams.get("body")}).catch(()=>{})});mt.matches||ne();re(document.querySelector(".wish"),mt);ee();ae(document.getElementById("boards"),mt);var Ft=document.querySelector(".app");if(!mt.matches){Ft.classList.add("plays");let t=4/6-.005,e=matchMedia("(min-width: 1000px)").matches?110:28,i={},y=(r,c,n,f)=>new IntersectionObserver(p=>{i[r]=f(p.pop().intersectionRatio),Ft.classList.toggle("asked",i.rows||i.tally)},{threshold:c,rootMargin:n}).observe(Ft.querySelector("."+r));y("rows",t,`99999px 0px -${e}px 0px`,r=>r>=t),y("tally",.98,`-${document.querySelector(".bar").offsetHeight+6}px 0px 99999px 0px`,r=>r<.98)}var ce=document.documentElement.classList;if(window.__world&&ce.contains("live")){try{oe(window.__world)}catch{ce.remove("live")}mt.addEventListener("change",()=>location.reload())}})();
