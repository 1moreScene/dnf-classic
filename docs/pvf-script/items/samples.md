# 原 PVF 物品样例与注释

原文保留，包括过时写法、拼写和畸形引号。样例只证明作者注释和实例，不证明本 EXE 仍支持全部字段。

## creature/creaturesample.cre

条目 SHA-256：`84f508d45397b9cbcfcede5ec44e5a83a109dee9987cebc82c8471a1f2947c0a`。行号按解码后的 LF 计数。

```text
   1: // 크리쳐 스크립트 파일 셈플 //
   2: 
   3: [name] `햄스터`								// 크리쳐의 이름
   4: [width] 10 10								// 순서대로 X축, Y축 폭 (픽셀값)
   5: [floating height] 0							// 0이면 지상형, 1이상이면 부유형 (값 = 부유 높이)	
   6: 
   7: [layer] `[bottom]`							// 그리기 레이어. `[close]` `[normal]` `[bottom]` `[closeback]` `[middleback]` `[distantback]` 중 택일
   8: 
   9: [skill recovery time] 10000					// 한번 공격 후 다시 공격 대기 상태가 되기까지의 시간
  10: [over skill recovery time] 100000			// 오버스킬 차지타임
  11: [direction correct] 1						// 현재 이동중인 방향을 바라보게 할지 여부 (기본값 1)
  12: [move speed]								// 이동 속도
  13: 286 238										// X축 기본, 대각선
  14: 114 95										// Y축 기본, 대각선
  15: 70											// Z축
  16: [gravity] 1500								// 중력값. 기본은 1500
  17: [start level] 1								// 시작 레벨
  18: [permission level] 1						// 캐릭터 레벨 제한(크리쳐를 사용할 수 있는 최소 레벨)
  19: [max level]	50								// 크리쳐 레벨 제한
  20: [parent max level] 50						// 캐릭터 레벨 제한(크리쳐에 영향을 줄 수 있는 최고 레벨)
  21: [artifact slot] 							// `red``blue``green` 입력. 안쓰는건 적지 않음.
  22: `red`
  23: `blue`
  24: `green`
  25: [/artifact slot]
  26: [learn overskill level] 10					// 오버 스킬 습득 레벨
  27: [skill MP] 30					// 소모 MP
  28: [over skill MP] 50
  29: 
  30: // 애니메이션 리스트. 없는 것은 적지 않아도 됨. 혹은 ``로 넣으면 없는 것으로 처리 //
  31: [basic motion] `stay.ani`					// 기본 모션 애니메이션 파일 이름
  32: [walk motion] `walk.ani`					// 걷기 모션 애니메이션 파일 이름
  33: [run motion] `run.ani`						// 달리기 모션 애니메이션 파일 이름
  34: [skill motion] `skill.ani`					// 스킬 모션
  35: [over skill motion] `overskill.ani`			// 오버스킬 모션
  36: [response motion] `response.ani`			// 울음 모션
  37: [special motion] `special.ani`				// 특별 모션	//뭔가 다른 상태를 추가 할 때 사용
  38: 
  39: [basic under effect] `stay.ani`				// 기본 모션 언더 이펙트
  40: [walk under effect] `walk.ani`				// 걷기 모션 언더 이펙트
  41: [run under effect] `run.ani`				// 달리기 모션 언더 이펙트
  42: [skill under effect] `skill.ani`			// 스킬 모션 언더 이펙트
  43: [over skill under effect] `overskill.ani`	// 오버스킬 모션 언더 이펙트
  44: [response under effect] `response.ani`		// 울음 모션 언더 이펙트
  45: [special under motion] `special.ani`		// 특별 모션 언더 이펙트
  46: 
  47: [basic over effect] `stay.ani`				// 기본 모션 오버 이펙트
  48: [walk over effect] `walk.ani`				// 걷기 모션 오버 이펙트
  49: [run over effect] `run.ani`					// 달리기 모션 오버 이펙트
  50: [skill over effect] `skill.ani`				// 스킬 모션 오버 이펙트
  51: [over skill over effect] `overskill.ani`	// 오버스킬 모션 오버 이펙트
  52: [response over effect] `response.ani`		// 울음 모션 오버 이펙트
  53: [special over motion] `special.ani`			// 특별 모션 오버 이펙트
  54: 
  55: [additional animation] `[basic]` -2 `stay2.ani`  // 추가 애니메이션 state 종류, layer 번호, 애니파일명 (state 종류는 `[basic]`, `[walk]` `[run]` `[response]` `[skill]` `[over skill]` 중 택 1)
  56: 
  57: [default particle] `basic.ptl`				// 항상 붙어 있는 파티클
  58: 
  59: [response sound tag] `R_BIRD_CRY_A`
  60: 
  61: [revision x] 20					// 크리쳐 인벤토리에 나올때 좌표 보정 값 x
  62: [revision y] 0					// 크리쳐 인벤토리에 나올때 좌표 보정 값 y
  63: 
  64: [etc motion]						// 하드코딩용 모션 애니메이션 파일 이름 리스트 (순서가 중요함)
  65: `Attack.ani`
  66: [/etc motion]						// 반드시 이것으로 닫아줘야 함
  67: 
  68: // 공격 정보 리스트. 없는 것은 ``로 넣으면 없는 것으로 처리 //
  69: [attack info]						// 하드코딩용 공격 정보
  70: `skill.atk`
  71: `overskill.atk`
  72: [/attack info]						// 반드시 이것으로 닫아줘야 함
  73: 
  74: //스킬과 오버스킬에 대한 피어싱 수치 없는 경우도 표시 해야 함 (1000 0)
  75: [piercing] 
  76: 1000		0	// 관통력, UI표시 여부(0 표시안함 / 1 표시)  - 표시 안할 경우 아티펙트의 보너스 수치를 받지 않음 
  77: 50			1
  78: [/piercing]
  79: 
  80: [skill type] `[active]`			// `[active]`, `[passive]` 중 택 1 , 없으면 `[active]`로 인식
  81: [over skill type] `[passive]`
  82: 
  83: [skill string index]
  84: 2215					// 스킬명
  85: 2216					// 스킬 설명
  86: 2217					// 오버스킬명
  87: 2218					// 오버스킬 설명
  88: [/skill string index]
  89: 
  90: [skill level values]
  91: 10						// 스킬 레벨, 값 최소치(첫번째)
  92: 60						// 스킬 레벨, 값 최대치(첫번째)
  93: [/skill level values]
  94: 
  95: [over skill level values]
  96: 3						// 오버 스킬 레벨, 값 최소치(첫번째)
  97: 50						// 오버 스킬 레벨, 값 최대치(첫번째)
  98: -3						// 오버 스킬 레벨, 값 최소치(두번째)
  99: -50						// 오버 스킬 레벨, 값 최대치(두번째)
 100: [/over skill level values]
 101: 
 102: [int data]							// 하드코딩에서 사용하는 정수 자료들의 리스트
 103: 600
 104: 234
 105: [/int data]							// 반드시 이것으로 닫아줘야 함
 106: 
 107: [string data]						// 하드코딩에서 사용하는 문자열 자료들의 리스트
 108: `DESTROY_SOUND`
 109: [/string data]						// 반드시 이것으로 닫아줘야 함
 110: 
 111: [evolution quest] 0					// 진화 퀘스트가 필요한가 (0: 필요없음, 1: 필요함)
 112: [evolution creature id] 2 				// 진화되는 크리쳐 아이디 (0: 진화가 안됨)
 113: [evolution level] 20					// 진화 가능한 레벨
 114: 
```

## sample/creaturesample.equ

条目 SHA-256：`0805b22997f2cb37d1c1878ab4046c3a5e257a7aadba1ce71d17b3e31e56315b`。行号按解码后的 LF 计数。

```text
   1: [name] `챠프의 알`
   2: [name2] `An Egg of Charp`
   3: [creature species] 7		// 종족명 인덱스
   4: [grade] 1
   5: [attach type] `[free]`
   6: [creation rate] 0
   7: [weight] 0
   8: [usable job]
   9: `[all]`
  10: [/usable job]
  11: [minimum level] 1
  12: 
  13: [icon] `Item/IconAcc.img` 66
  14: [field image] `Item/FieldImage.img` 6
  15: 
  16: [equipment type] `[creature]` 10
  17: [sub type] 1			// 0 : 크리쳐, 1 : 알, 2 : 캡슐
  18: [price] 100
  19: [cool time] 10000
  20: 
  21: [creature minimum level] 10			//사용하기 위한 크리쳐 최소 레벨
  22: 
  23: [creature physical attack] 10			// 크리쳐 물리 공격력
  24: [creature magical attack] 10			// 크리쳐 마법 공격력
  25: [creature skill consume mp rate] -10.00		// 크리쳐 스킬 소모MP 비율(%)
  26: [creature skill charge time rate] -10.00	// 크리쳐 차지 타임 비율(%)
  27: [creature skill over charge time rate] -10.00	// 크리쳐 오버 차지 타임 비율(%)
  28: [creature experience amount] 10.00		// 크리쳐 경험치 획득량 비율(%)
  29: [creature physical critical hit] 5.0		// 크리쳐 물리 크리티컬 히트
  30: [creature magical critical hit] 5.0		// 크리쳐 마법 크리티컬 히트
  31: [creature stuck] -3.0				// 크리쳐 스턱률
  32: 
  33: [MP MAX rate] 30.0		// 장착시 MP 최대치 증가비율(%)
  34: 
  35: [move wav] `NECKLACE_TOUCH`
  36: 
  37: [set item master] -1
  38: 
  39: [hatch item id] 63003		// 크리쳐 알에서 부화시 생성될 크리쳐 인덱스
  40: 
  41: [int data]
  42: 63006	1000			// 크리쳐 캡슐에서 나올 크리쳐 알 인덱스와 상대 확률
  43: 63007	1000
  44: 
  45: 300				// 만복도 풀일때 버프타임 시간 (sec)
  46: -20				// 버프시 크리쳐 차지 타임 비율 (%, 오버타임 포함)
  47: 30 				// 먹이 사용시 만복도 증가량
  48: [/int data]
  49: 
  50: 
```

## sample/equipmentsample-gunnerweapon.equ

条目 SHA-256：`80e83b9c730b9d4ed918bfb23a70647df0e8d93c9be63e5a605362df58dce4c0`。行号按解码后的 LF 计数。

```text
   1: // 장비 스크립트 파일 샘플 //
   2: 
   3: [name] `수라도`
   4: [name2] `Blade of Sura`
   5: [explain]					// 장비의 설명. 줄 바꿈도 가능.
   6: `수라도는
   7: 블라블라블라블라
   8: ..라네`
   9: [flavor text]
  10: `수라가 썼다고 한다`
  11: [grade] 3				// 장비의 등급
  12: [attach type] 0				// 귀속 타입 (0:귀속 아님, 1:귀속, 2:완전귀속(버리기도 불가))
  13: [creation rate] 3				// 생성 비율 (주의 : 너무 큰 수를 쓰면 안됨. 10 이하를 추천)
  14: [weight] 300				// 무게 (단위 : 10g)
  15: [usable job]			// 사용 가능 캐릭터 목록의 시작
  16: `[swordman]`					// `[swordman]` `[fighter]` `[all]` 의 선택이 있다.
  17: [/usable job]			// 반드시 이것으로 닫아줘야 함
  18: [minimum level] 37				// 사용하기 위한 최소 레벨.
  19: [required skill] 128				// 사용하기 위해 필요한 스킬. 없으면 항목을 지우거나 -1로 넣을 것
  20: 
  21: [icon] `EquipmentIcon.img` 0		// 아이콘 이미지 파일과 프레임 인덱스
  22: [field image] `EquipmentField.img` 1	// 땅에 떨여져 있을 때의 이미지 파일과 프레임 인덱스
  23: [custom animation]			// 하드코딩에서 사용하는 커스텀 애니메이션 파일 이름들
  24: `Title.ani`
  25: [/custom animation]
  26: 
  27: [equipment type] `[weapon]` 2			// `[hat avatar]` `[hair avatar]` `[breast avatar]` `[face avatar]`
  28: 					// `[waist avatar]` `[coat avatar]` `[pants avatar]` `[shoes avatar]`
  29: 					// `[weapon]` `[title name]` `[coat]` `[shoulder]` `[pants]` `[shoes]` `[waist]`
  30: 					// `[amulet]` `[wrist]` `[ring]`중 택1
  31: 					// 뒤의 숫자는 가격 테이블 인덱스. 가격이 없거나 따로 입력할거면 0으로 입력
  32: 
  33: [price] 100				// 가격. 테이블에서 읽을 거라면 넣을 필요 없다.
  34: 
  35: [sub type] 1				// 장비의 서브 타입. (ex : 검, 도끼, 메이스) 필요 없으면 적지 않아도 됨.
  36: 					// 칭호의 경우 0:자유, 1:강제(벗을 수 없음)
  37: 
  38: [price] 100				// 가격. 테이블에서 읽을 거라면 넣을 필요 없다.
  39: 
  40: [cool time] 1000				// 장착시 쿨타임
  41: 
  42: [durability] 133				// 내구력. 0이면 무한대
  43: 
  44: // 변화 능력치들. 변화량이 0인 것은 적지 않아도 된다. //
  45: [HP MAX] +10				// 앞의 + 기호는 생략해도 됨
  46: [MP MAX] +27
  47: [physical attack] +100
  48: [physical defense] +10
  49: [magical attack] -10
  50: [magical defense] -26
  51: [equipment physical attack] 100
  52: [equipment physical defense] 25
  53: [equipment magical defense] 38
  54: 
  55: [fire resistance] +17
  56: [water resistance] +3
  57: [dark resistance] +37
  58: [light resistance] -37
  59: [all elemental resistance] +10
  60: 
  61: [slow resistance] 18
  62: [freeze resistance] 39
  63: [poison resistance] 11
  64: [stun resistance] 33
  65: [curse resistance] 10
  66: [blind resistance] 10
  67: [lightning resistance] 24
  68: [stone resistance] 3
  69: [sleep resistance] 33
  70: [deelement resistance] 1
  71: [deadlystrike resistance] 2
  72: [bleeding resistance] 32
  73: [all activestatus resistance] +2
  74: 
  75: [piercing resistance] 12
  76: [stuck resistance] 33
  77: 
  78: [inventory limit] +30
  79: [HP regen speed] +2
  80: [MP regen speed] -2
  81: [move speed] +1
  82: [attack speed] +2
  83: [cast speed] +3
  84: [hit recovery] +3
  85: [jump power] +10
  86: 
  87: // 공격 보정값 : 무기에만 효과가 있음. 없거나 0이면 적지 않아도 됨 //
  88: [elemental property] `[dark element]`				// `[no element]` `[fire element]` `[water element]` `[dark element]` `[light element]` 중 택일. `[no element]`이면 안적어도 됨
  89: [active status] `[curse]` 37 100	// 제일 앞은 공격에 의해 걸리는 상태 이상 종류.
  90: 				// `[none]` `[slow]` `[freeze]` `[poison]` `[stun]` `[curse]` `[blind]`
  91: 				// `[lightning]` `[stone]` `[sleep]` `[deelement]` `[deadlystrike]` `[bleeding]`
  92: 				// `[haste]` `[bless]` `[element]`
  93: 				// 중 택일 (`[none]`이면 안적어도 됨)
  94: 				// 두번째는 걸릴 확률 (`[none]`을 적었으면 아무 값이나 적을 것)
  95: 				// 세번째는 걸릴 강도 (`[none]`을 적었으면 아무 값이나 적을 것)
  96: [push aside] +10
  97: [lift up] +27
  98: [critical hit] +5.0			// 크리티컬 히트 확률 상승치
  99: [stuck] -1.0				// 스턱 학률 변화치
 100: [HP drain] 1
 101: [MP drain] 1
 102: [ignore defense] 1
 103: 
 104: [skill levelup]				// 장비를 장착하면 올라가는 스킬과 레벨 레스트.
 105: `[swordman]` 10 1				// 직업 (`[swordman]` `[fighter]` `[common]`) 스킬인덱스 레벨
 106: `[fighter]` 1 33
 107: [/skill levelup]
 108: 
 109: [variation] 0 1			// 애니메이션 베리에이션 인덱스
 110: 
 111: // 애니메이션 리스트. 없는 것은 적지 않아도 됨. 혹은 ``로 넣으면 없는 것으로 처리 //
 112: [LAYER] 100				// 새로운 레이어의 시작. 뒤의 숫자는 레이어 인덱스
 113: [waiting motion] `SwordStay.ani`		// 대기 모션 애니메이션 파일 이름
 114: [move motion] `SwordMove.ani`		// 대기 모션 애니메이션 파일 이름
 115: [sit motion] `SwordSit.ani`		// 앉기 모션 애니메이션 파일 이름
 116: [damage motion 1] `SwordDamage1.ani`	// 데미지 모션1 애니메이션 파일 이름
 117: [damage motion 2] `SwordDamage2.ani`	// 데미지 모션2 애니메이션 파일 이름
 118: [down motion] `SwordDown.ani`		// 다운 모션 애니메이션 파일 이름
 119: [overturn motion] `SwordOverturn.ani`		// 뒤집힌 모션 애니메이션 파일 이름
 120: [jump motion] `SwordJump.ani`		// 점프 모션 애니메이션 파일 이름
 121: [jumpattack motion] `SwordJumpAttack.ani`	// 점프공격 모션 애니메이션 파일 이름
 122: [rest motion] `SwordRest.ani`		// 휴식 모션 애니메이션 파일 이름
 123: [throw motion 1-1] `SwordThrow1.ani`		// 투척 모션1 모으기 애니메이션 파일 이름
 124: [throw motion 1-2] `SwordThrow2.ani`		// 투척 모션1 발사 애니메이션 파일 이름
 125: [throw motion 2-1] `SwordCast1.ani`		// 투척 모션2 모으기 애니메이션 파일 이름
 126: [throw motion 2-2] `SwordCast2.ani`		// 투척 모션2 발사 애니메이션 파일 이름
 127: [dash motion] `SwordDash.ani`		// 대시 모션 애니메이션 파일 이름
 128: [dashattack motion] `SwordDashAttack.ani`	// 대시공격 모션 애니메이션 파일 이름
 129: [getitem motion] `SwordGetItem.ani`	// 아이템 줍기 모션 애니메이션 파일 이름
 130: [buff motion] `Buff.ani			// 버프 모션 애니메이션 파일 이름
 131: [attack motion]				// 공격 모션 애니메이션 파일 이름 리스트
 132: `Attack1.ani`
 133: `Attack2.ani`
 134: [/attack motion]				// 반드시 이것으로 닫아줘야 함
 135: [etc motion]				// 하드코딩용 모션 애니메이션 파일 이름 리스트 (순서가 중요함)
 136: ``					// 장착 캐릭터의 기타 모션과 순서가 일치해야 한다.
 137: `PowerUp.ani`				// 애니가 없으면 ``를 넣어서라도 순서를 맞춰야 함
 138: [/etc motion]				// 반드시 이것으로 닫아줘야 함
 139: 
 140: [LAYER] -3				// 새로운 레이어의 시작. 뒤의 숫자는 레이어 인덱스
 141: [waiting motion] `SwordStay2.ani`		// 대기 모션 애니메이션 파일 이름
 142: [move motion] `SwordMove2.ani`		// 이동 모션 애니메이션 파일 이름
 143: [sit motion] `SwordSit2.ani`		// 앉기 모션 애니메이션 파일 이름
 144: [dash motion] `SwordDash2.ani`		// 대시 모션 애니메이션 파일 이름
 145: [dashattack motion] `SwordDashAttack2.ani`	// 대시공격 모션 애니메이션 파일 이름
 146: [jumpattack motion] `SwordJumpAttack2.ani`	// 점프공격 모션 애니메이션 파일 이름
 147: [getitem motion] `SwordGetItem2.ani`	// 아이템 줍기 모션 애니메이션 파일 이름
 148: 
 149: [move wav] `MOVE_SOUND`		// 땅에 떨어질 때, 아이템 옮길 때(장착 포함) 나는 소리
 150: 
 151: // 커스텀 효과음 리스트
 152: [custom wav]
 153: `WHIP_SOUND`
 154: `HIT_SOUND`
 155: [/custom wav]
 156: 
 157: [set name] `권투셋`
 158: 
 159: [set item]				// 이 아이템과 셋트를 이루는 아이템 인덱스들의 목록 (자신 제외)
 160: 112
 161: 113
 162: 114
 163: [/set item]				// 이걸로 닫기
 164: 
 165: [set ability]				// 이걸 붙이면 이 이후의 능력치들은 셋트 아이템 장착시의 추가 능력치로 인식한다
 166: [HP MAX] + 3
 167: // ... 이 중간은 생략한다. 기본 능력치에 적을 수 있는 것은 다 가능. 형식 동일
 168: [skill levelup]
 169: `[swordman]` 10 1
 170: [/skill levelup]
 171: 
 172: [set item master] 111		// 만일 어떤 아이템에서 [set item] 으로 자신을 지정하고 있다면
 173: 					// 이 태그로 그 아이템의 인덱스를 적어주어야 한다.
 174: 					// 이걸 적을 때는 [set item] [set ability]는 적을 필요 없다.
 175: 
 176: [int data]				// 하드코딩용 정수 자료들. 기본값을 다를 거면 적지 않거나 -1로 적음
 177: 4	// 일반 공격 최대 연사 수
 178: 4	// 점프 공격 최대 연사 수
 179: 80	// 점프 공격 반동 (= x축 속도)
 180: 85	// 반응 시간 (키 입력 후 발사까지)
 181: 105	// 발사 후 딜레이
 182: 800	// 장전 속도 (1000이 기본값, %로 적용됨)
 183: 100	// 난사 속도 (100이 기본, %값)
 184: 95	// 이동사격 추가 연사 딜레이
 185: 0	// 관통력 : 핸드캐넌은 건드리면 클남.
 186: 880	// 뽑는 속도 (1000이 기본값, %로 적용됨)
 187: [/int data]
 188: 
 189: [string data]				// 하드코딩용 문자열 자료들
 190: `Character/Gunner/Particle/UAttack.ptl`	// 일반 위 공격 총 파티클 절대경로. 기본값이면 안적거나 `` (좌표는 왼쪽 기준)
 191: `Character/Gunner/Particle/DAttack.ptl`	// 일반 아래 공격 총 파티클 절대경로. 기본값이면 안적거나 `` (좌표는 왼쪽 기준)
 192: `Character/Gunner/Particle/JAttack.ptl`	// 점프 공격 총 파티클 절대경로. 기본값이면 안적거나 `` (좌표는 왼쪽 기준)
 193: `SHOOT1`				// 기본 총 발사 효과음 사운드 태그. 기본값이면 안적거나 ``
 194: `SHOOT2`				// 최종 총 발사 효과음 사운드 태그. 기본값이면 안적거나 ``
 195: `HIT1`					// 타격 효과음 사운드 태그. 기본값이면 안적거나 ``
 196: `HIT2`					// 헤드샷 타격 효과음 사운드 태그. 기본값이면 안적거나 ``
 197: [/string data]
```

## sample/equipmentsample.equ

条目 SHA-256：`0619b42d7718abe2390a01fddd0ace2c03bddef867b16d05dcb2a25356d43c59`。行号按解码后的 LF 计数。

```text
   1: // 장비 스크립트 파일 샘플 //
   2: 
   3: // 장비 스크립트 파일 샘플 //
   4: 
   5: 
   6: 
   7: [packagable] 0	// 소포로 부칠수없음, 기본값이 부칠수있음이므로 주의
   8: 
   9: [avatar select ability]
  10: `[MOVE_SPEED]`	`+`	100		
  11: `[HP MAX]`	`+`	1.0
  12: `[MAGICAL_DEFENSE]`	`*`	2.0
  13: `[SKILL_LEVEL]`	`[swordman]`	40	2	// 직업, 인덱스, 레벨
  14: [/avatar select ability]
  15: 
  16: 
  17: // [avatar select ability] 에서 아래의 항목을 사용할수 있음
  18: `[HP MAX]`					
  19: `[MP MAX]`					
  20: 
  21: `[PHYSICAL_ATTACK]`						
  22: `[PHYSICAL_DEFENSE]`						
  23: `[MAGICAL_ATTACK]`						
  24: `[MAGICAL_DEFENSE]`					
  25: `[EQUIPMENT_PHYSICAL_ATTACK]`				
  26: `[EQUIPMENT_PHYSICAL_DEFENSE]`				
  27: `[EQUIPMENT_MAGICAL_ATTACK]`				
  28: `[EQUIPMENT_MAGICAL_DEFENSE]`				
  29: 
  30: `[ELEMENT_TOLERANCE_FIRE]`				
  31: `[ELEMENT_TOLERANCE_WATER]`				
  32: `[ELEMENT_TOLERANCE_DARK]`				
  33: `[ELEMENT_TOLERANCE_LIGHT]`				
  34: `[ELEMENT_TOLERANCE_ALL]`			
  35: 
  36: `[ACTIVESTATUS_TOLERANCE_SLOW]`				
  37: `[ACTIVESTATUS_TOLERANCE_FREEZE]`				
  38: `[ACTIVESTATUS_TOLERANCE_POISON]`				
  39: `[ACTIVESTATUS_TOLERANCE_STUN]`				
  40: `[ACTIVESTATUS_TOLERANCE_CURSE]`				
  41: `[ACTIVESTATUS_TOLERANCE_BLIND]`			
  42: `[ACTIVESTATUS_TOLERANCE_LIGHTNING]`			
  43: `[ACTIVESTATUS_TOLERANCE_STONE]`				
  44: `[ACTIVESTATUS_TOLERANCE_SLEEP]`				
  45: `[ACTIVESTATUS_TOLERANCE_DEELEMENT]`			
  46: `[ACTIVESTATUS_TOLERANCE_DEADLYSTRIKE]`	
  47: `[ACTIVESTATUS_TOLERANCE_BLEEDING]`				
  48: `[ACTIVESTATUS_TOLERANCE_PIERCE]`				
  49: `[ACTIVESTATUS_TOLERANCE_STUCK]`			
  50: `[ACTIVESTATUS_TOLERANCE_CONFUSE]`					
  51: `[ACTIVESTATUS_TOLERANCE_HOLD]`				
  52: `[ACTIVESTATUS_TOLERANCE_ALL]`		
  53: 
  54: `[INVENTORY_MAX_WEIGHT]`				
  55: `[HP_REGENRATE]`				
  56: `[MP_REGENRATE]`				
  57: `[MP_REGENRATE_PERCENT_UP]`			
  58: `[MOVE_SPEED]`				
  59: `[ATTACK_SPEED]`				
  60: `[CAST_SPEED]`				
  61: `[HIT_RECOVERY]`				
  62: `[JUMP_POWER]`					
  63: 
  64: `[CRITICAL]`		
  65: `[SKILL_LEVEL]`		
  66: 
  67: 
  68: + 만 허용되는 값
  69: HP 회복율
  70: MP 회복율
  71: 이동속도
  72: 공격속도
  73: 캐스트속도
  74: 크리티컬확율
  75: MP회복율 증가
  76: 모든 상태이상저항력 증가
  77: 모든 속성저항력 증가
  78: 장비 물리공격
  79: 장비 물리방어
  80: 장비 마법공격
  81: 장비 마법방어
  82: 스킬레벨
  83: 
  84: 
  85: 
  86: 
  87: 
  88: [name] `수라도`
  89: [name2] `Blade of Sura`
  90: [explain]					// 장비의 설명. 줄 바꿈도 가능.
  91: `수라도는
  92: 블라블라블라블라
  93: ..라네`
  94: [flavor text]
  95: `수라가 썼다고 한다`
  96: [grade] 3				// 장비의 등급
  97: [attach type] `[free]`				// 귀속 타입 `[free]` `[trade]` `[trade delete]` `[sealing]` 중 택일
  98: [creation rate] 3				// 생성 비율 (주의 : 너무 큰 수를 쓰면 안됨. 10 이하를 추천)
  99: [rarity] 0				// 레어리티. 0:커먼 1:언커먼 2:레어 3:유니크 4:에픽
 100: [weight] 300				// 무게 (단위 : 10g)
 101: [usable job]			// 사용 가능 캐릭터 목록의 시작
 102: `[swordman]`					// `[swordman]` `[fighter]` `[all]` 의 선택이 있다.
 103: [/usable job]			// 반드시 이것으로 닫아줘야 함
 104: [minimum level] 37				// 사용하기 위한 최소 레벨.
 105: [required skill] 128				// 사용하기 위해 필요한 스킬. 없으면 항목을 지우거나 -1로 넣을 것
 106: [control index] 50				// 사용하기 위한 발컨지수 제한. 적은 수치(0~100) 이하의 발컨지수인 경우에만 가능.
 107: 
 108: [icon] `EquipmentIcon.img` 0		// 아이콘 이미지 파일과 프레임 인덱스
 109: [field image] `EquipmentField.img` 1	// 땅에 떨여져 있을 때의 이미지 파일과 프레임 인덱스
 110: [custom animation]			// 하드코딩에서 사용하는 커스텀 애니메이션 파일 이름들
 111: `Title.ani`
 112: [/custom animation]
 113: 
 114: [equipment type] `[weapon]` 2			// `[hat avatar]` `[hair avatar]` `[breast avatar]` `[face avatar]`
 115: 					// `[waist avatar]` `[coat avatar]` `[pants avatar]` `[shoes avatar]`
 116: 					// `[weapon]` `[title name]` `[coat]` `[shoulder]` `[pants]` `[shoes]` `[waist]`
 117: 					// `[amulet]` `[wrist]` `[ring]`중 택1
 118: 					// 뒤의 숫자는 가격 테이블 인덱스. 가격이 없거나 따로 입력할거면 0으로 입력
 119: 
 120: [hide equipment] `[hat avatar]`		// 장착시 숨길 장비지정. 레이어도 지정해줘야합니다. 숨길장비가 없으면 없어도 상관없습니다. 
 121: 					// `[hat avatar]` `[hair avatar]` `[breast avatar]` `[face avatar]`
 122: 					// `[waist avatar]` `[coat avatar]` `[pants avatar]` `[shoes avatar]`
 123: 					// `[weapon]` 중 택1. 
 124: 						
 125: [hide layer] 				// 숨길 장비의 레이어 지정. 지정할수 있는 레이어수에 제한 없습니다. 숨길장비가 없으면 없어도 상관없습니다. 
 126: 800
 127: 2000
 128: [/hide layer]				// 끝나면 막아주세요. 
 129: 
 130: 
 131: [sub type] 1				// 장비의 서브 타입. (ex : 검, 도끼, 메이스) 필요 없으면 적지 않아도 됨.
 132: 					// 칭호의 경우 0:자유, 1:강제(벗을 수 없음)
 133: 
 134: [price] 100				// 가격. 테이블에서 읽을 거라면 넣을 필요 없다.
 135: [cash] 1200				// 캐쉬 가격
 136: [medal] 3				// 메달 가격
 137: [value] 50				// 유저가 상점에 되파는 금액
 138: [finish point price] 10			// FP가격
 139: 
 140: //
 141: // 수리비의 기준이 되는 가격
 142: //
 143: // 따로지정하지않으면 [value] 의 값이, [value] 도 지정되어있지않으면 [price] 의 값으로 대체된다.
 144: //
 145: //{
 146: [repair price] 50
 147: // }
 148: 
 149: [cool time] 1000				// 장착시 쿨타임
 150: 
 151: [durability] 133				// 내구력. 0이면 무한대
 152: 
 153: // 변화 능력치들. 변화량이 0인 것은 적지 않아도 된다. //
 154: [HP MAX] +10				// 앞의 + 기호는 생략해도 됨
 155: [MP MAX] +27
 156: [physical attack] +100
 157: [physical defense] +10
 158: [magical attack] -10
 159: [magical defense] -26
 160: [equipment physical attack] 100
 161: [equipment physical defense] 25
 162: [equipment magical attack] 100
 163: [equipment magical defense] 38
 164: [physical absolute damage] 100		// 물리 절대 데미지
 165: [physical damage reduce] 100		// 물리 데미지 보정
 166: [physical absolute defense] 20.0	// 물리 절대 방어. %값
 167: [magical absolute damage] 100		// 마법 절대 데미지
 168: [magical damage reduce] 100		// 마법 데미지 보정
 169: [magical absolute defense] 20.0		// 마법 절대 방어. %값
 170: 
 171: [fire resistance] +17
 172: [water resistance] +3
 173: [dark resistance] +37
 174: [light resistance] -37
 175: [all elemental resistance] +10
 176: 
 177: [rigidity] +1000	// 경직도 1000 증가
 178: [fire attack] +100	// 화속성 공격도 100 증가
 179: [water attack] +101	// 수속성 공격도 101 증가
 180: [dark attack] +102	// 암속성 공격도 102 증가
 181: [light attack] +103	// 명속성 공격도 103 증가
 182: 
 183: [slow resistance] 18
 184: [freeze resistance] 39
 185: [poison resistance] 11
 186: [stun resistance] 33
 187: [curse resistance] 10
 188: [blind resistance] 10
 189: [lightning resistance] 24
 190: [stone resistance] 3
 191: [sleep resistance] 33
 192: [deelement resistance] 1
 193: [deadlystrike resistance] 2
 194: [bleeding resistance] 32
 195: [confuse resistance] 33
 196: [hold resistance] -3
 197: [all activestatus resistance] +2
 198: 
 199: [piercing resistance] 12
 200: [stuck resistance] 33 // (0.1% 단위)
 201: 
 202: [inventory limit] +30
 203: [HP regen speed] +2
 204: [MP regen speed] -2
 205: [MP regen speed rate] 0.1	// %증가 (임시 예외 처리)
 206: [move speed] +1
 207: [attack speed] +2
 208: [cast speed] +3
 209: [hit recovery] +3
 210: [jump power] +10
 211: [room list move speed rate] +1.0	// 마을에서의 이동속도 지정
 212: 
 213: // 공격 보정값 : 무기에만 효과가 있음. 없거나 0이면 적지 않아도 됨 //
 214: [elemental property] `[dark element]`				// `[no element]` `[fire element]` `[water element]` `[dark element]` `[light element]` 중 택일. `[no element]`이면 안적어도 됨
 215: [active status] `[curse]` 37.3 100	// 제일 앞은 공격에 의해 걸리는 상태 이상 종류.
 216: 				// `[none]` `[slow]` `[freeze]` `[poison]` `[stun]` `[curse]` `[blind]`
 217: 				// `[lightning]` `[stone]` `[sleep]` `[deelement]` `[deadlystrike]` `[bleeding]`
 218: 				// `[haste]` `[bless]` `[element]`
 219: 				// 중 택일 (`[none]`이면 안적어도 됨)
 220: 				// 두번째는 걸릴 확률 (`[none]`을 적었으면 아무 값이나 적을 것)
 221: 				// 세번째는 걸릴 강도 (`[none]`을 적었으면 아무 값이나 적을 것)
 222: 
 223: 
 224: 
 225: [skill data up] `[fighter]` 12 `[static]` 2 1 200
 226: // 직업
 227: // 스킬 인덱스, 
 228: // 변경할 데이터 타입[static data, level info]
 229: // 데이터 인덱스
 230: // 수치적용(0), 비율적용%(1)
 231: // 수치
 232: 
 233: 
 234: 
 235: [push aside] +10
 236: [lift up] +27
 237: [critical hit] +5.0		// 크리티컬 히트 확률 상승치
 238: [stuck] -1.0			// 스턱 학률 변화치
 239: [ignore defense] 1
 240: [human damage rate] +2.5	// 살상 비율 변화치. %값
 241: [fort damage rate] -31.2	// 파괴 비율 변화치. %값
 242: [monster damage rate] 100.0	// 괴수 (아머카테고리가 0개인 녀석들을 위한) 공격 비율. 소수점 가능, %값, 100이 기본
 243: 
 244: [HP drain] 1
 245: [MP drain] 1
 246: 
 247: [skill levelup]				// 장비를 장착하면 올라가는 스킬과 레벨 레스트.
 248: `[swordman]` 10 1				// 직업 (`[swordman]` `[fighter]` `[common]`) 스킬인덱스 레벨
 249: `[fighter]` 1 33
 250: [/skill levelup]
 251: 
 252: [variation] 0 1			// 애니메이션 베리에이션 인덱스
 253: 
 254: // 애니메이션 리스트. 없는 것은 적지 않아도 됨. 혹은 ``로 넣으면 없는 것으로 처리 //
 255: [LAYER] 100				// 새로운 레이어의 시작. 뒤의 숫자는 레이어 인덱스
 256: [waiting motion] `SwordStay.ani`		// 대기 모션 애니메이션 파일 이름
 257: [move motion] `SwordMove.ani`		// 대기 모션 애니메이션 파일 이름
 258: [sit motion] `SwordSit.ani`		// 앉기 모션 애니메이션 파일 이름
 259: [damage motion 1] `SwordDamage1.ani`	// 데미지 모션1 애니메이션 파일 이름
 260: [damage motion 2] `SwordDamage2.ani`	// 데미지 모션2 애니메이션 파일 이름
 261: [down motion] `SwordDown.ani`		// 다운 모션 애니메이션 파일 이름
 262: [overturn motion] `SwordOverturn.ani`		// 뒤집힌 모션 애니메이션 파일 이름
 263: [jump motion] `SwordJump.ani`		// 점프 모션 애니메이션 파일 이름
 264: [jumpattack motion] `SwordJumpAttack.ani`	// 점프공격 모션 애니메이션 파일 이름
 265: [rest motion] `SwordRest.ani`		// 휴식 모션 애니메이션 파일 이름
 266: [throw motion 1-1] `SwordThrow1.ani`		// 투척 모션1 모으기 애니메이션 파일 이름
 267: [throw motion 1-2] `SwordThrow2.ani`		// 투척 모션1 발사 애니메이션 파일 이름
 268: [throw motion 2-1] `SwordCast1.ani`		// 투척 모션2 모으기 애니메이션 파일 이름
 269: [throw motion 2-2] `SwordCast2.ani`		// 투척 모션2 발사 애니메이션 파일 이름
 270: [dash motion] `SwordDash.ani`		// 대시 모션 애니메이션 파일 이름
 271: [dashattack motion] `SwordDashAttack.ani`	// 대시공격 모션 애니메이션 파일 이름
 272: [getitem motion] `SwordGetItem.ani`	// 아이템 줍기 모션 애니메이션 파일 이름
 273: [buff motion] `Buff.ani			// 버프 모션 애니메이션 파일 이름
 274: [attack motion]				// 공격 모션 애니메이션 파일 이름 리스트
 275: `Attack1.ani`
 276: `Attack2.ani`
 277: [/attack motion]				// 반드시 이것으로 닫아줘야 함
 278: [etc motion]				// 하드코딩용 모션 애니메이션 파일 이름 리스트 (순서가 중요함)
 279: ``					// 장착 캐릭터의 기타 모션과 순서가 일치해야 한다.
 280: `PowerUp.ani`				// 애니가 없으면 ``를 넣어서라도 순서를 맞춰야 함
 281: [/etc motion]				// 반드시 이것으로 닫아줘야 함
 282: 
 283: [LAYER] -3				// 새로운 레이어의 시작. 뒤의 숫자는 레이어 인덱스
 284: [waiting motion] `SwordStay2.ani`		// 대기 모션 애니메이션 파일 이름
 285: [move motion] `SwordMove2.ani`		// 이동 모션 애니메이션 파일 이름
 286: [sit motion] `SwordSit2.ani`		// 앉기 모션 애니메이션 파일 이름
 287: [dash motion] `SwordDash2.ani`		// 대시 모션 애니메이션 파일 이름
 288: [dashattack motion] `SwordDashAttack2.ani`	// 대시공격 모션 애니메이션 파일 이름
 289: [jumpattack motion] `SwordJumpAttack2.ani`	// 점프공격 모션 애니메이션 파일 이름
 290: [getitem motion] `SwordGetItem2.ani`	// 아이템 줍기 모션 애니메이션 파일 이름
 291: 
 292: [move wav] `MOVE_SOUND`		// 땅에 떨어질 때, 아이템 옮길 때(장착 포함) 나는 소리
 293: 
 294: // 커스텀 효과음 리스트
 295: [custom wav]
 296: `WHIP_SOUND`
 297: `HIT_SOUND`
 298: [/custom wav]
 299: 
 300: [set name] `권투셋`
 301: 
 302: [set item]				// 이 아이템과 셋트를 이루는 아이템 인덱스들의 목록 (자신 제외)
 303: 112
 304: 113
 305: 114
 306: [/set item]				// 이걸로 닫기
 307: 
 308: [set ability]				// 이걸 붙이면 이 이후의 능력치들은 셋트 아이템 장착시의 추가 능력치로 인식한다
 309: 
 310: [fullset explain]				// 세트아이템을 모두 모았을 때 나올 설명
 311: `이걸 다모으면 호돌돌사마가 우웩한다.`
 312: 
 313: [HP MAX] + 3
 314: // ... 이 중간은 생략한다. 기본 능력치에 적을 수 있는 것은 다 가능. 형식 동일
 315: [skill levelup]
 316: `[swordman]` 10 1
 317: [/skill levelup]
 318: 
 319: [set item master] 111		// 만일 어떤 아이템에서 [set item] 으로 자신을 지정하고 있다면
 320: 					// 이 태그로 그 아이템의 인덱스를 적어주어야 한다.
 321: 					// 이걸 적을 때는 [set item] [set ability]는 적을 필요 없다.
 322: 
 323: [part set index] 0	// etc/equipmentPartset.etc 에 지정한 데이터의 인덱스
 324: 
 325: [int data]				// 하드코딩용 정수 자료들
 326: 3
 327: 4
 328: [/int data]
 329: 
 330: [string data]				// 하드코딩용 문자열 자료들
 331: `ASDF.ptl`
 332: `ASDF2.ptl`
 333: [/string data]
 334: 
 335: 
 336: // 공격시 1% 확룔로 자기 자신에게 30초간 경직도를 10000 증가 시킨다.
 337: [if] 
 338: [cooltime] 60000
 339: [attack success] 1
 340: [/if] 
 341: [then] 
 342: [target] `myself`
 343: [duration] 30000
 344: [probability] 1
 345: [stat] `rigidity` `+` 10000
 346: [/then] 
```

## sample/petsample.pet

条目 SHA-256：`202f425652dcbe34419c59f34d24b16c52c366b78101c4756cf3f9a062ec4a91`。行号按解码后的 LF 计数。

```text
   1: // 신수 스크립트 파일 샘플 //
   2: 
   3: [name] `햄스터`		// 신수의 이름
   4: [width] 10 10		// 순서대로 X축, Y축 폭 (픽셀값)
   5: [floating height] 0		// 0이면 지상형, 1이상이면 부유형 (값 = 부유 높이)
   6: 
   7: [layer] `[bottom]`		// 그리기 레이어. `[close]` `[normal]` `[bottom]` `[closeback]` `[middleback]` `[distantback]` 중 택일
   8: 
   9: [recovery time] 10000	// 한번 공격 후 다시 공격 대기 상태가 되기까지의 시간
  10: [direction correct] 1		// 현재 이동중인 방향을 바라보게 할지 여부 (기본값 1)
  11: [move speed]		// 이동 속도
  12: 286 238			// X축 기본, 대각선
  13: 114 95			// Y축 기본, 대각선
  14: 70			// Z축
  15: [gravity] 1500		// 중력값. 기본은 1500
  16: 
  17: // 애니메이션 리스트. 없는 것은 적지 않아도 됨. 혹은 ``로 넣으면 없는 것으로 처리 //
  18: [basic motion] `Stay.ani`		// 기본 모션 애니메이션 파일 이름
  19: [etc motion]			// 하드코딩용 모션 애니메이션 파일 이름 리스트 (순서가 중요함)
  20: `Attack.ani`
  21: [/etc motion]			// 반드시 이것으로 닫아줘야 함
  22: 
  23: // 공격 정보 리스트. 없는 것은 적지 않아도 됨. 혹은 ``로 넣으면 없는 것으로 처리 //
  24: [attack info]			// 하드코딩용 공격 정보
  25: `Fire.atk`
  26: [/attack info]			// 반드시 이것으로 닫아줘야 함
  27: 
  28: [int data]			// 하드코딩에서 사용하는 정수 자료들의 리스트
  29: 600
  30: 234
  31: [/int data]			// 반드시 이것으로 닫아줘야 함
  32: 
  33: [string data]			// 하드코딩에서 사용하는 문자열 자료들의 리스트
  34: `DESTROY_SOUND`
  35: [/string data]			// 반드시 이것으로 닫아줘야 함
```

## sample/stackablesample-legacy.stk

条目 SHA-256：`5dd0c806540ad0728d33ee65a6b9a71c18ffcb540838944629ea8ecc69b78c69`。行号按解码后的 LF 计数。

```text
   1: [name] `격투기 무기 뽑기`
   2: [explain]
   3: `격투가 무기를 뽑아봅시다!`
   4: [grade] 1
   5: [creation rate] 90
   6: [weight] 5
   7: [usable job]
   8: `[all]`
   9: [/usable job]
  10: [minimum level] 1
  11: 
  12: [stackable type] `[legacy]` 0		// 타입은 `[legacy]`로
  13: 
  14: [icon] `Item/IconMaterial.img` 38
  15: [field image] `Item/FieldImage.img` 23
  16: 
  17: [move wav] `BONE_TOUCH`
  18: 
  19: [int data]
  20: 1001					// 아무 아이템도 안 걸렸을 때 나올 기본 아이템.
  21: 
  22: 10001 288				// 나올 아이템의 인덱스와 확률. 확률은 십만분율 (0.001%)
  23: 2342 301				// ex) 2342번 아이템 0.301% 확률로 나옴
  24: 3222 1					// ex) 3222번 아이템 0.001% 확률로 나옴
  25: 4222 5000
  26: 2222 243
  27: [/int data]
```

## sample/stackablesample-monster_card.stk

条目 SHA-256：`5c10b93ecf1854788b64c0639b52107e97c85cc4188ef9c30b98ff2a09105230`。行号按解码后的 LF 计数。

```text
   1: //[name] `테스트 몬스터 카드`			
   2: //[name2] `Sample of monster cards`
   3: [explain]
   4: `불타는 그라카락`									// 몬스터 출몰 던전
   5: [flavor text]
   6: `버그는 만들지 않으려 했는데... - 밀레니엄 메지션`
   7: [grade] 3
   8: [attach type] `[free]`
   9: [weight] 10
  10: [usable job]
  11: `[all]`
  12: [/usable job]
  13: 
  14: [icon] `Item/IconStackable.img` 16
  15: [field image] `Item/FieldImage.img` 23
  16: 
  17: [stackable type] `[material]` 4
  18: [sub type] 1										// 몬스터 카드임을 나타냄!!
  19: [price] 120
  20: 
  21: [move wav] `BONE_TOUCH`
  22: 
  23: [string data]
  24: `Interface/MonsterCard/cut_cardimage.img`	// 몬스터 카드 이미지팩
  25: `[weapon]`					// 인첸트 대상 (장비 부위)
  26: `[foil]` 					// 포일
  27: `[unlimited challenge]`				// 이벤트명칭
  28: [/string data]
  29: 
  30: [int data]
  31: 1				// 몬스터 카드 이미지 인덱스
  32: 3000			// 몬스터 인덱스
  33: [/int data]
  34: 
  35: [enchant]
  36: 	// 변화 능력치들. 변화량이 0인 것은 적지 않아도 된다. //
  37: 	[HP MAX] +10				// 앞의 + 기호는 생략해도 됨
  38: 	[MP MAX] +27
  39: 	[physical attack] +100
  40: 	[physical defense] +10
  41: 	[magical attack] -10
  42: 	[magical defense] -26
  43: 	[equipment physical attack] 100
  44: 	[equipment physical defense] 25
  45: 	[equipment magical attack] 100
  46: 	[equipment magical defense] 38
  47: 	[physical absolute damage] 100		// 물리 절대 데미지
  48: 	[physical damage reduce] 100		// 물리 데미지 보정
  49: 	[physical absolute defense] 20.0	// 물리 절대 방어. %값
  50: 	[magical absolute damage] 100		// 마법 절대 데미지
  51: 	[magical damage reduce] 100		// 마법 데미지 보정
  52: 	[magical absolute defense] 20.0		// 마법 절대 방어. %값
  53: 
  54: 	[fire resistance] +17
  55: 	[water resistance] +3
  56: 	[dark resistance] +37
  57: 	[light resistance] -37
  58: 	[all elemental resistance] +10
  59: 
  60: 	[slow resistance] 18
  61: 	[freeze resistance] 39
  62: 	[poison resistance] 11
  63: 	[stun resistance] 33
  64: 	[curse resistance] 10
  65: 	[blind resistance] 10
  66: 	[lightning resistance] 24
  67: 	[stone resistance] 3
  68: 	[sleep resistance] 33
  69: 	[deelement resistance] 1
  70: 	[deadlystrike resistance] 2
  71: 	[bleeding resistance] 32
  72: 	[confuse resistance] 33
  73: 	[hold resistance] -3
  74: 	[all activestatus resistance] +2
  75: 
  76: 	[piercing resistance] 12
  77: 	[stuck resistance] 33 // (0.1% 단위)
  78: 
  79: 	[inventory limit] +30
  80: 	[HP regen speed] +2
  81: 	[MP regen speed] -2
  82: 	[MP regen speed rate] 0.1	// %증가 (임시 예외 처리)
  83: 	[move speed] +1
  84: 	[attack speed] +2
  85: 	[cast speed] +3
  86: 	[hit recovery] +3
  87: 	[jump power] +10
  88: 	[room list move speed rate] +1.0	// 마을에서의 이동속도 지정
  89: 
  90: 	// 공격 보정값 : 무기에만 효과가 있음. 없거나 0이면 적지 않아도 됨 //
  91: 	[elemental property] `[dark element]`				// `[no element]` `[fire element]` `[water element]` `[dark element]` `[light element]` 중 택일. `[no element]`이면 안적어도 됨
  92: 	[active status] `[curse]` 37.3 100	// 제일 앞은 공격에 의해 걸리는 상태 이상 종류.
  93: 					// `[none]` `[slow]` `[freeze]` `[poison]` `[stun]` `[curse]` `[blind]`
  94: 					// `[lightning]` `[stone]` `[sleep]` `[deelement]` `[deadlystrike]` `[bleeding]`
  95: 					// `[haste]` `[bless]` `[element]`
  96: 					// 중 택일 (`[none]`이면 안적어도 됨)
  97: 					// 두번째는 걸릴 확률 (`[none]`을 적었으면 아무 값이나 적을 것)
  98: 					// 세번째는 걸릴 강도 (`[none]`을 적었으면 아무 값이나 적을 것)
  99: 
 100: 
 101: 
 102: 	[skill data up] `[fighter]` 12 `[static]` 2 1 200
 103: 	// 직업
 104: 	// 스킬 인덱스, 
 105: 	// 변경할 데이터 타입[static data, level info]
 106: 	// 데이터 인덱스
 107: 	// 수치적용(0), 비율적용%(1)
 108: 	// 수치
 109: 
 110: 
 111: 
 112: 	[push aside] +10
 113: 	[lift up] +27
 114: 	[critical hit] +5.0		// 크리티컬 히트 확률 상승치
 115: 	[stuck] -1.0			// 스턱 학률 변화치
 116: 	[ignore defense] 1
 117: 	[human damage rate] +2.5	// 살상 비율 변화치. %값
 118: 	[fort damage rate] -31.2	// 파괴 비율 변화치. %값
 119: 	[monster damage rate] 100.0	// 괴수 (아머카테고리가 0개인 녀석들을 위한) 공격 비율. 소수점 가능, %값, 100이 기본
 120: 
 121: 	[HP drain] 1
 122: 	[MP drain] 1
 123: 
 124: 	[skill levelup]				// 장비를 장착하면 올라가는 스킬과 레벨 레스트.
 125: 	`[swordman]` 10 1				// 직업 (`[swordman]` `[fighter]` `[common]`) 스킬인덱스 레벨
 126: 	`[fighter]` 1 33
 127: 	[/skill levelup]
 128: [/enchant]
```

## sample/stackablesample-pandora.stk

条目 SHA-256：`69b3c9aab5f188ac3e836da385109182dd28efc94fc648dc3a059d64a274142b`。行号按解码后的 LF 计数。

```text
   1: [name] `판도라의 상자`
   2: [explain]
   3: `판도라의 상자를 열면 orz`
   4: [grade] 1
   5: [creation rate] 90
   6: [weight] 5
   7: [usable job]
   8: `[all]`
   9: [/usable job]
  10: [minimum level] 1
  11: 
  12: [stackable type] `[pandora box]` 0		// 타입은 `[pandora box]`로
  13: 
  14: [icon] `Item/IconMaterial.img` 38
  15: [field image] `Item/FieldImage.img` 23
  16: 
  17: [move wav] `BONE_TOUCH`
  18: 
  19: [int data]
  20: 1001			// 아무 아이템도 안 걸렸을 때 나올 기본 아이템.
  21: 
  22: 			// 아이템이 장비일경우 개수에 1개 지정할 것!!!
  23: 
  24: 10001 288 20		// 나올 아이템의 인덱스와 확률과 개수. 확률은 십만분율 (0.001%)
  25: 2342 301 10		// ex) 2342번 아이템 0.301% 확률로 10 개 나옴
  26: 3222 1 25		// ex) 3222번 아이템 0.001% 확률로 25 개 나옴
  27: 4222 5000 30
  28: 2222 243 20
  29: [/int data]
  30: 
```

## sample/stackablesample-recipe.stk

条目 SHA-256：`3a4c76268b7a0c53c783ba3070f6b417e016b2112fc3a0dd88d221ef0b4e38b1`。行号按解码后的 LF 计数。

```text
   1: [name] `던&파 레서피`
   2: [explain]
   3: `던&파를 만드는 방법!`
   4: [grade] 1
   5: [creation rate] 90
   6: [weight] 5
   7: [usable job]
   8: `[all]`
   9: [/usable job]
  10: [minimum level] 1
  11: 
  12: [stackable type] `[recipe]` 0		// 타입은 `[recipe]`로
  13: 
  14: [icon] `Item/IconMaterial.img` 38
  15: [field image] `Item/FieldImage.img` 23
  16: 
  17: [move wav] `BONE_TOUCH`
  18: 
  19: [int data]
  20: 3					// 필요한 아이템의 종류 수
  21: 27 1					// 아이템의 인덱스, 아이템 수. (필요한 아이템 종류만큼 반복)
  22: 28 4					// ex) 지금은 27번 1개 28번 4개 29번 2개가 필요함
  23: 29 2
  24: 
  25: 2					// 생성되는 아이템의 종류 수
  26: 10001 1					// 아이템의 인덱스, 아이템 수. (생성되는 아이템 종류만큼 반복)
  27: 77 3					// ex) 지금은 10001번 1개, 77번 3개가 생성됨
  28: 
  29: 2					// 필요한 스킬의 종류 수 (없으면 0, 직업에 무관하게 인덱스로만 체크)
  30: 140 1					// 스킬 인덱스, 최소 레벨 (필요한 스킬의 종류만큼 반복)
  31: 142 7					// ex) 지금은 140번 스킬 1레벨, 142번 스킬 7레벨 이상 필요함
  32: 
  33: 1					// 필요 등급. 0:모두 가능 1:프리미엄. 안적으면 0
  34: [/int data]
  35: 
  36: [string data]
  37: // 레서피 타입.
  38: // 세공 - [craftmanship]
  39: // 방직 - [weaving]
  40: // 기계 - [machinary]
  41: // 화학 - [chemistry]
  42: // 중에서 택일
  43: // 대소문자 정확히 맞출것!!
  44: `[craftmanship]`
  45: [/string data]
  46: 
```

## sample/stackablesample-stackable_legacy.stk

条目 SHA-256：`9d0608375be5e51a16f7c7207e644e4ce5cf8d8c027f0aa92799934943edf70c`。行号按解码后的 LF 计数。

```text
   1: [name] `격투기 무기 뽑기`
   2: [explain]
   3: `격투가 무기를 뽑아봅시다!`
   4: [grade] 1
   5: [creation rate] 90
   6: [weight] 5
   7: [usable job]
   8: `[all]`
   9: [/usable job]
  10: [minimum level] 1
  11: 
  12: [stackable type] `[stackable legacy]` 0		// 타입은 `[legacy]`로
  13: 
  14: [icon] `Item/IconMaterial.img` 38
  15: [field image] `Item/FieldImage.img` 23
  16: 
  17: [move wav] `BONE_TOUCH`
  18: 
  19: [int data]
  20: 1001 1					// 아무 아이템도 안 걸렸을 때 나올 기본 아이템. 기본 아이템 겟수
  21: 
  22: 10001 288 1				// 나올 아이템의 인덱스와 확률. 확률은 십만분율 (0.001%), 아이템이 몇개 나올지.
  23: 2342 301  1				// ex) 2342번 아이템 0.301% 확률로 나옴
  24: 3222 1	  1				// ex) 3222번 아이템 0.001% 확률로 나옴
  25: 4222 5000 1
  26: 2222 243  1
  27: [/int data]
  28: 
  29: //스텍커블인 경우 [int data]의 세번째 인자에 의해 나올 겟수가 결정 되지만 장비는 무조건 1개. 
  30: //무조건 1개라고 해서 값이 없어도 되는건 아니다.
```

## sample/stackablesample-throwitem.stk

条目 SHA-256：`a059508b890b108f2dcf4be331c7e355bdc14925791f7f0fef1eaea2fca39c0d`。行号按解码后的 LF 计数。

```text
   1: [name] `부메랑`
   2: [explain]
   3: `부메랑`
   4: [grade] 1
   5: [creation rate] 90
   6: [weight] 5
   7: [usable job]
   8: `[all]`
   9: [/usable job]
  10: [minimum level] 1
  11: 
  12: [stackable type] `[throw]` 0			// 타입은 `[throw]` 으로
  13: 
  14: [icon] `Item/IconMaterial.img` 38
  15: [field image] `Item/FieldImage.img` 23
  16: 
  17: [move wav] `BONE_TOUCH`
  18: 
  19: [applying range] 200 // 픽셀단위 정원형 반지름, 투척아이템을 위한 태그는 아니고 특수효과를 주는 아이템들에 많이 사용
  20: 
  21: [int data]
  22: 50001					// 생성할 패시브 오브젝트 인덱스
  23: 0					// 패시브 오브젝트 생성시 넣을 인자
  24: 0					// 발사 전 딜레이 (발사 전 오래 모으게 하려면 이 변수를 늘인다. 기본값 0)
  25: 450					// 발사 후 딜레이 (발사 후 경직시간을 키우려면 이 변수를 늘인다. 기본값 500 정도)
  26: 0					// 반영시킬 속도 (0:공격속도, 1:캐스트속도)
  27: 100					// 기본 속도 배수 (%) (동작을 빠르게 발사하려면 100 이상을 적어준다. 속도 = 반영시킬 속도 * 배수 / 100)
  28: [/int data]
  29: 
  30: [string data]
  31: `PassiveObject/ThrowItem/Particle/Boomerang.ptl`	// 오브젝트의 경로를 지정할 파티클 스크립트. 절대 경로
  32: `THROW`							// 투척시 낼 효과음 태그
  33: [/string data]
```

## sample/stackablesample.stk

条目 SHA-256：`59a3001d5c73dcbd34711bb461a8672dbd1f7c09467709f752b72d9c7e130f8b`。行号按解码后的 LF 计数。

```text
   1: // 소모품 스크립트 파일 샘플 //
   2: 
   3: [packagable] 0	// 소포로 부칠수없음, 기본값이 부칠수있음이므로 주의
   4: 
   5: [name] `포션`
   6: [name2] `Potion'
   7: [explain]					// 소모품의 설명. 줄 바꿈도 가능.
   8: `포션은
   9: 죽어갈때
  10: 먹을 것`
  11: [flavor text]
  12: `죽을 때 먹으면 좋다는 전설이 있다`
  13: [grade] 6				// 소모품의 등급
  14: [attach type] `[free]`				// 귀속 타입 `[free]` `[trade]` `[trade delete]` `[sealing]` 중 택일
  15: [creation rate] 2				// 생성 비율 (주의 : 너무 큰 수를 쓰면 안됨. 10 이하를 추천)
  16: [rarity] 0				// 레어리티. 0:커먼 1:언커먼 2:레어 3:유니크 4:에픽
  17: [weight] 5				// 무게 (단위 : 10g)
  18: [usable job]			// 사용 가능 캐릭터 목록의 시작
  19: `[all]`					// `[swordman]` `[fighter]` `[all]` 등의 선택이 있다.
  20: [/usable job]			// 반드시 이것으로 닫아줘야 함
  21: [minimum level] 0				// 사용하기 위한 최소 레벨.
  22: 
  23: [icon] `StackableIcon.img` 2		// 아이콘 이미지 파일과 프레임 인덱스
  24: [field image] `StackableField.img` 1	// 땅에 떨여져 있을 때의 이미지 파일과 프레임 인덱스
  25: 
  26: [stackable type] `[waste]` 14			// 소모품의 타입.
  27: // `[waste]` `[material]` `[recipe]` `[throw]` `[set]` `[legacy]` `[quest]` `[etc]` `[creature]` `[feed]`
  28: // `[cera package]` `[package]`
  29: 					// 뒤의 숫자는 가격 테이블 인덱스. 가격이 없다면 0 입력.
  30: 					// 가격을 따로 입력해도 되팔기/수리 가격은 이것을 따라간다.
  31: [price] 100				// 가격. 테이블에서 읽을 거라면 넣을 필요 없다.
  32: [cash] 1200				// 캐쉬 가격
  33: [medal] 5				// 메달 가격
  34: [value] 50				// 유저가 상점에 되파는 금액
  35: [finish point price] 10			// FP가격
  36: 
  37: [cool time] 1000				// 사용한 뒤 액티브 스킬과 소모품의 사용을 막을 시간. ms단위이며 `[waste]`와 `[throw]`에만 유효하다.
  38: [쿨타입 그룹] 0				// 속하는 쿨타임 그룹. -1이거나 안쓰면 그룹 없이 자기 자신에만 적용.
  39: [party cooltime] 1			// 1이면 파티쿨타임적용
  40: 
  41: [move wav] `MOVE_SOUND`		// 땅에 떨어질 때, 아이템 옮길 때(장착 포함) 나는 소리
  42: 
  43: [use wav] `사용할 때 나올 효과음의 태그`
  44: 
  45: [int data]				// 하드코딩용 정수 자료들
  46: 3
  47: 4
  48: [/int data]
  49: 
  50: [string data]				// 하드코딩용 문자열 자료들
  51: `ASDF.ptl`
  52: `ASDF2.ptl`
  53: [/string data]
  54: 
  55: [applying range] 100				// 적용 범위
  56: 
  57: //
  58: // 이 아이템이 `[cera package]` 이거나 `[package]` 일때
  59: [package data]
  60: 정수:아이템인덱스 정수:아이템갯수
  61: [/package data]
  62: //
  63: 
  64: // 자신에게 60초동안 아래의 효과 적용
  65: [stat change]
  66: `+` 1000 `rigidity`	// 소모품 사용시 경직도 1000 증가
  67: `+` 100 `fire attack`	// 소모품 사용시 화속성 공격도 100 증가
  68: `+` 101 `water attack`	// 소모품 사용시 수속성 공격도 101 증가
  69: `+` 102 `dark attack`	// 소모품 사용시 암속성 공격도 102 증가
  70: `+` 103 `light attack`	// 소모품 사용시 명속성 공격도 103 증가
  71: [/stat change]
  72: [stat change duration] 60000 `myself`
```

## stackable/quest/metalicsample_vilmark.stk

条目 SHA-256：`af737c3608dba9377f33a638698a0d0d1f7a2b44aba6fbf4ae70f68ec7ac9914`。行号按解码后的 LF 计数。

```text
   1: [name] <13::name_4354>
   2: [name2] <13::name2_4354>
   3: [grade] 1
   4: [attach type] `[trade]`
   5: [rarity] 2
   6: [usable job]
   7: `[all]`
   8: [/usable job]
   9: [minimum level] 1
  10: 
  11: [icon] `Item/stackable/quest.img` 105
  12: 
  13: [stackable type] `[quest]` 0
  14: 
  15: [move wav] `SCRAP_TOUCH`
  16: 
  17: 
  18: 
  19: 
  20: 
  21: 
```

## stackable/quest/sample_refinedteranite.stk

条目 SHA-256：`f742bd9c92dbdec751a207510839b68c54b1b4794d0a60759c1b949185712439`。行号按解码后的 LF 计数。

```text
   1: [name] <13::name_4231>
   2: [name2] <13::name2_4231>
   3: [grade] 1
   4: [attach type] `[trade]`
   5: [rarity] 1
   6: [usable job]
   7: `[all]`
   8: [/usable job]
   9: [minimum level] 1
  10: 
  11: [icon] `Item/stackable/material.img` 125
  12: 
  13: [stackable type] `[quest]` 0
  14: 
  15: [move wav] `IRON_TOUCH`
  16: 
  17: 
  18: 
  19: 
  20: 
  21: 
```

## stackable/quest/sample_refinedteranite2.stk

条目 SHA-256：`40622d9d40b9e0b7d7b97007f5222d7d92601856fd0ecf06c105d6f3bc928d01`。行号按解码后的 LF 计数。

```text
   1: [name] <13::name_4234>
   2: [name2] <13::name2_4234>
   3: [grade] 1
   4: [attach type] `[trade]`
   5: [rarity] 1
   6: [usable job]
   7: `[all]`
   8: [/usable job]
   9: [minimum level] 1
  10: 
  11: [icon] `Item/stackable/material.img` 125
  12: 
  13: [stackable type] `[quest]` 0
  14: 
  15: [move wav] `IRON_TOUCH`
  16: 
  17: 
  18: 
  19: 
  20: 
  21: 
```
