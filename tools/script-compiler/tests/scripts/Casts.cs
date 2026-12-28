// is, as, is with a declaration and casts between scripts, null too, and a script behind the type of all of them.
using UnityEngine;
using UdonSharp;

public class Casts : UdonSharpBehaviour
{
    public Animal[] animals;
    public UdonSharpBehaviour any;
    UdonSharpBehaviour[] kept = new UdonSharpBehaviour[2];
    int looked;

    Animal Next(int i) { looked++; return animals[i]; }

    void Start()
    {
        for (int i = 0; i < animals.Length; i++)
        {
            Animal a = animals[i];
            Debug.Log("is " + (a is Animal) + (a is Dog) + (a is Puppy) + (a is Cat) + (a is UdonSharpBehaviour) + (Next(i) is Dog));
            Dog d = a as Dog;
            Debug.Log("as " + (d == null) + (Next(i) as Cat == null));
            if (a is Puppy p) Debug.Log("puppy " + p.Bark() + p.age);
            else if (Next(i) is Cat c && c.lives > 0) Debug.Log("cat " + c.lives);
            if (!(a is Dog dog)) continue;
            Debug.Log("dog " + dog.Bark() + ((Dog)a).age + ((Animal)dog).age);
        }
        Animal none = null;
        Dog nobody = (Dog)none;
        Debug.Log("null " + (none is Dog) + (none as Dog == null) + (nobody == null) + (none is Animal x));

        Debug.Log("any " + (any is Cat) + ((Cat)any).lives);
        any = animals[1];
        kept[0] = any;
        kept[1] = this;
        Debug.Log("kept " + (kept[0] is Dog) + (kept[1] is Casts) + (kept[1] is Animal) + ((Casts)kept[1]).looked + ((Dog)kept[0]).Bark());
        Animal back = (Animal)any;
        Debug.Log("back " + back.age + (any == back) + (GetComponent<UdonSharpBehaviour>() == this));
    }
}

public class Animal : UdonSharpBehaviour { public int age; }
public class Cat : Animal { public int lives = 9; }
public class Dog : Animal { public virtual string Bark() { return "woof"; } }
public class Puppy : Dog { public override string Bark() { return "yip"; } }
