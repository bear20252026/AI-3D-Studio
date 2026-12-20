// The same five-second cue is used for body sampling, cloth and replay.
const {sin,cos,PI,exp}=Math
export function cue(t) {
 const a=2*PI*t/5,weight=sin(a)*.86+.14*sin(3*a),air=sin(2*a-.3),turn=sin(a-.64)
 const x=.032*weight,k=x*180/PI/.858
 const blink=exp(-(((t-1.05)/.062)**2))+exp(-(((t-3.76)/.069)**2))
 const eye=.255+blink*.741
 return {x,k,weight,turn,air,
  angles:{spine_01:[.8*turn,-.7*weight,.25*air],spine_02:[1.15*turn,-.52*weight,.26*air],
    spine_03:[.84*turn,-.37*weight,.21*air],spine_04:[.3*turn,0,.3*air],
    neck_01:[3.8*turn,.8*sin(a+.5),.9*air],neck_02:[2.1*turn,.52*weight,.7*air],
    head:[3.6*turn,.95*weight,1.08*sin(2*a-.68)]},
  expression:{eyeBlinkL:eye,eyeBlinkR:eye,eyeLookUpL:.197+.035*air,eyeLookUpR:.197+.035*air,
    eyeLookRightL:.18*(1+cos(a-.32)),eyeLookRightR:.18*(1+cos(a-.32)),mouthCornerPullL:.28+.13*air,mouthCornerPullR:.25+.115*air}}
}
export function animate(s,t){
 const c=cue(t),angles={...s.angles,...c.angles}
 for(const [side,sign] of [['l',1],['r',-1]]){
   const add=(name,k,v)=>{const n=name+'_'+side;angles[n]=angles[n].slice();angles[n][k]+=v}
   add('thigh',1,sign*c.k);add('foot',1,-sign*c.k)
   add('upperarm',1,-.78*c.air+.45*c.weight*sign)
   add('lowerarm',2,.73*c.air*sign)
 }
 return {...s,angles,translations:{...s.translations,pelvis:[c.x,0,0]},head:{...s.head,rawExpression:{...s.head.rawExpression,...c.expression}}}
}
