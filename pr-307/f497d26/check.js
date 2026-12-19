async (page,{captures,kind})=>{
 const main=page.getByRole('main'),nav=page.getByRole('navigation').first();
 page.setDefaultTimeout(9000);
 const go=async name=>nav.getByRole('button',{name}).click();
 const results=[];
 const snap=async name=>{
   await page.evaluate(()=>document.fonts.ready);
   await page.waitForTimeout(320);
   if(await page.evaluate(()=>document.documentElement.scrollWidth>innerWidth+1))throw Error('overflow '+name);
   await page.screenshot({path:captures+'/'+name+'.png',animations:'disabled',scale:'css'});
   results.push(name);
 };
 const config=async(lang,scheme,width,height)=>{
  await page.setViewportSize({width:960,height:850});
  await page.emulateMedia({colorScheme:scheme,reducedMotion:'reduce'});
  await go(/^(Paramètres|Settings)$/);
  const loc=main.locator('[data-setting="locale"]').getByRole('combobox');
  await loc.waitFor();
  if(await loc.inputValue()!==lang)await loc.selectOption(lang);
  await page.waitForFunction(l=>document.documentElement.lang===l,lang);
  await page.evaluate(s=>document.documentElement.style.backgroundColor=s==='dark'?'#202020':'#f3f3f3',scheme);
  await page.setViewportSize({width,height});
 };
 await config("fr","dark",960,850);
 await go(/^Éclairage/);
 await main.getByText("Remise en place de l’éclairage en attente",{exact:true}).waitFor();
 await main.getByText(/Seule la session affichée/).waitFor();
 for(const name of ["Réessayer","Capturer","Vérifier maintenant"]){
  const b=main.getByRole('button',{name,exact:true});
  await b.waitFor();
  if(!await b.isDisabled())throw Error('unexpected enabled action '+name);
  results.push('disabled: '+name);
 }
 await snap('owed-fr-dark');
 await go(/^Accueil$/);
 await go(/^Éclairage/);
 await main.getByText(/Seule la session affichée/).waitFor();
 await config("en","light",960,850);
 await go(/^Lighting/);
 await main.getByRole("button",{name:/Retry|Try again/}).waitFor();
 await page.setViewportSize({width:600,height:900});
 await snap('owed-en-light');
 return {status:'pass',summary:results};
}
